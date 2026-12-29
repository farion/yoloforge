use super::*;

#[test]
fn completed_archives_do_not_poll_for_retired_order_repairs() {
    let mut app=crate::tests::fixture();
    let snapshot=app.snapshot.as_ref().unwrap().clone();
    let command=snapshot.commands[0].clone();
    app.view_intent_run(snapshot.tickets[0].id,Some(command.id));
    let tab=&mut app.tabs[0];
    tab.initialized.insert(command.id);
    tab.cursors.insert(command.id,100);
    tab.statuses.insert(command.id,ArchiveStatus {session_id:command.session_id(),revision:1,
        captured_unix_ms:1,final_scan_complete:true});
    app.poll_tabs();
    assert!(!app.tabs[0].loading.contains_key(&command.id));
}

#[test]
fn native_order_repairs_use_update_cursors_not_content_sequences_or_older_anchor_numbers() {
    let mut app=crate::tests::fixture();
    let snapshot=app.snapshot.as_ref().unwrap().clone();
    let command=snapshot.commands[0].clone();
    app.view_intent_run(snapshot.tickets[0].id,Some(command.id));
    let row=|id:&str,sequence,kind:&str|ArchivedMessage {sequence,sample_revision:1,captured_unix_ms:1,
        message:serde_json::json!({"id":id,"type":kind,"text":id})};
    let receive=|app:&mut App,request,mode,entries,positions,after,before| {
        app.tabs[0].loading.insert(command.id,(request,mode));
        app.backend.emit_for_test(Event::Archive(command.id,request,mode,Ok(Box::new(ArchiveWindow {
            status:None,entries,positions,next_after:after,next_before:before,latest_sequence:after,more_newer:false,
        }))));
        app.receive();
        assert!(!app.tabs[0].archive_errors.contains_key(&command.id));
    };
    receive(&mut app,1,ArchiveRead::Latest,vec![row("new",1,"user"),row("reply",2,"assistant")],
        BTreeMap::from([(1,1),(2,2)]),100,Some(1));
    // The metadata update references old content, so its body sequence is
    // below the forward cursor. Positions must still be replaced.
    receive(&mut app,2,ArchiveRead::Newer(100),
        vec![row("old",3,"user"),row("new",1,"user"),row("reply",2,"assistant")],
        BTreeMap::from([(3,0),(1,47),(2,49)]),200,None);
    assert_eq!(app.tabs[0].message_positions["new"],47);
    let ordered=crate::conversation::ordered_messages(app.tabs[0].archives[&command.id].iter()
        .map(|entry|(command.id,entry.clone())),false,Some(&app.tabs[0].message_positions));
    assert_eq!(ordered.iter().map(|(_,e)|e.message["id"].as_str().unwrap()).collect::<Vec<_>>(),["old","new","reply"]);
    receive(&mut app,4,ArchiveRead::Older(Some(1)),vec![row("new",1,"user")],
        BTreeMap::from([(1,1)]),150,Some(3));
    assert_eq!(app.tabs[0].message_positions["new"],47,"a delayed page cannot undo a later position observation");
    receive(&mut app,3,ArchiveRead::Older(Some(1)),vec![row("old",3,"user")],
        BTreeMap::from([(3,0)]),300,Some(3));
    assert_eq!(app.tabs[0].cursors[&command.id],200,"older pages must not consume forward updates");
    assert_eq!(app.tabs[0].older_cursors[&command.id],3,"history anchors are identities, not ordered counters");
}

#[test]
fn historical_implementer_keeps_receiving_the_final_native_archive() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    let command = snapshot.commands[0].clone();
    app.view_intent_run(snapshot.tickets[0].id, Some(command.id));
    app.tabs[0].remember_phases([command.clone()]);
    // The compact poll now contains the Reviewer/Integrator, not this run.
    let compact = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    compact.commands.clear();
    compact.tickets[0].status = TicketState::WaitingAcceptance;
    let tool = |status| serde_json::json!({"id":"native-tool","type":"assistant","content":[
        {"type":"tool","id":"call","name":"shell","state":{"status":status,"input":{"command":"cargo check"}}}
    ]});
    let tab = &mut app.tabs[0];
    tab.initialized.insert(command.id);
    tab.cursors.insert(command.id, 1);
    tab.archives.insert(command.id, vec![std::sync::Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1, message: tool("running"),
    })]);
    tab.archive_refresh.insert(command.id);
    app.poll_tabs();
    let (request, mode) = *app.tabs[0].loading.get(&command.id)
        .expect("Historical phases must keep reading until their final archive arrives");
    assert_eq!(mode, ArchiveRead::Newer(1));
    app.backend.emit_for_test(Event::Archive(command.id, request, mode, Ok(Box::new(ArchiveWindow {
        status: Some(ArchiveStatus { session_id: command.session_id(), revision: 2,
            captured_unix_ms: 2, final_scan_complete: true }),
        entries: vec![
            ArchivedMessage { sequence: 2, sample_revision: 2, captured_unix_ms: 2, message: tool("completed") },
            ArchivedMessage { sequence: 3, sample_revision: 2, captured_unix_ms: 2,
                message: serde_json::json!({"id":"native-idle","type":"idle","outcome":"succeeded"}) },
        ],
        positions: BTreeMap::from([(2, 1), (3, 3)]),
        next_after: 3, latest_sequence: 3, next_before: None, more_newer: false,
    }))));
    app.receive();
    assert_eq!(app.tabs[0].archives[&command.id][0].message, tool("completed"));
    assert!(crate::conversation::current_turn_ended(&app.tabs[0].archives[&command.id],Some(&app.tabs[0].message_positions)));
    assert_eq!(app.tabs[0].cursors[&command.id], 3);
    app.poll_tabs();
    assert!(!app.tabs[0].loading.contains_key(&command.id), "A fully read final archive needs no polling");
}

#[test]
fn open_intent_follows_continuation_for_both_answer_and_composer() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let source = &mut snapshot.commands[0];
    source.state = CommandState::Succeeded;
    source.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    source.agent_progress.as_mut().unwrap().summary = "Previous migration summary".into();
    source.result = Some(CommandOutput::Agent { agent: source.agent_progress.clone().unwrap() });
    let source = source.clone();
    let intent = snapshot.tickets[0].id;
    app.view_intent_run(intent, Some(source.id));
    crate::tests::complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let frame = |app: &mut App| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        text
    };
    assert!(frame(&mut app).iter().any(|text| text == "Previous migration summary"));
    let mut next = source.clone();
    next.id = CommandId::new();
    next.created_unix_ms += 1;
    next.state = CommandState::Accepted;
    next.result = None;
    next.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    next.agent_progress.as_mut().unwrap().summary = "Working on header widgets".into();
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: source.session_root(), previous_command_id: source.id,
    });
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.push(next.clone());
    app.tabs[0].archives.insert(next.id, vec![std::sync::Arc::new(ArchivedMessage {
        sequence: 10, sample_revision: 1, captured_unix_ms: 10,
        message: serde_json::json!({"id":"next-prompt","type":"user","text":"Continue with header widgets"}),
    })]);
    let text = frame(&mut app);
    assert_eq!(app.tabs[0].selected_execution, Some(next.id));
    assert!(text.iter().any(|text| text == "Continue with header widgets"), "{text:?}");
    assert!(!text.iter().any(|text| text == "Previous migration summary"), "{text:?}");
    assert!(ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
        .expect("The current turn has a composer indicator").1);
    // Reopening must not change which execution supplies the answer/status.
    app.view_intent_run(intent, Some(next.id));
    let reopened = frame(&mut app);
    assert!(!reopened.iter().any(|text| text == "Previous migration summary"));
    // Native history is not hidden: the old answer stays before the new
    // prompt once its archive arrives, rather than becoming a tail fallback.
    app.tabs[0].archives.insert(source.id, vec![std::sync::Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: serde_json::json!({"id":"previous-answer","type":"assistant","text":"Previous migration summary"}),
    })]);
    let text = frame(&mut app);
    assert_eq!(text.iter().filter(|text| text.as_str() == "Previous migration summary").count(), 1);
    assert!(text.iter().position(|text| text == "Previous migration summary")
        < text.iter().position(|text| text == "Continue with header widgets"));
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let next = snapshot.commands.iter_mut().find(|command| command.id == next.id).unwrap();
    next.state = CommandState::Succeeded;
    next.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    next.agent_progress.as_mut().unwrap().summary = "Header widgets implemented".into();
    next.result = Some(CommandOutput::Agent { agent: next.agent_progress.clone().unwrap() });
    let text = frame(&mut app);
    assert!(text.iter().any(|text| text == "Header widgets implemented"), "{text:?}");
    assert_eq!(text.iter().filter(|text| text.as_str() == "Previous migration summary").count(), 1);
    assert!(!ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
        .unwrap().1);
}

#[test]
fn phase_continuation_preserves_attempt_phase_and_scroll_selection() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    let source = snapshot.commands[0].clone();
    app.view_intent_run(snapshot.tickets[0].id, Some(source.id));
    let mut next = source.clone();
    next.id = CommandId::new();
    next.created_unix_ms += 1;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: source.session_root(), previous_command_id: source.id,
    });
    let tab = &mut app.tabs[0];
    tab.follow = false;
    tab.scroll_to_end = false;
    // A newly loaded continuation can exist only in the phase cache.
    tab.remember_phases([next.clone()]);
    tab.follow_phase_continuation(&snapshot);
    assert_eq!(tab.selected_execution, Some(next.id));
    assert!(!tab.follow && !tab.scroll_to_end);
    let mut other = next.clone();
    other.id = CommandId::new();
    other.created_unix_ms += 1;
    other.agent_spec.as_mut().unwrap().continuation = None;
    let mut review = next.clone();
    review.id = CommandId::new();
    review.created_unix_ms += 2;
    review.agent_spec.as_mut().unwrap().role = "reviewer".into();
    tab.remember_phases([other, review]);
    tab.follow_phase_continuation(&snapshot);
    assert_eq!(tab.selected_execution, Some(next.id), "Never jump to another attempt or phase");
    tab.intent = None;
    tab.selected_execution = Some(source.id);
    tab.follow_phase_continuation(&snapshot);
    assert_eq!(tab.selected_execution, Some(source.id), "An explicit session history selection stays pinned");
}

#[test]
fn phase_refresh_updates_the_execution_used_by_the_activity_display() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let source = snapshot.commands[0].clone();
    let intent = snapshot.tickets[0].clone();
    app.view_intent_run(intent.id, Some(source.id));
    let ctx = app.backend.context().clone();
    let working = |app: &mut App| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
        ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
            .expect("The session composer must show its activity indicator").1
    };
    assert!(working(&mut app));
    let refresh = |command| Event::IntentPhaseRefresh(intent.id, Ok(Box::new(desktop_reads::IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        intent: desktop_reads::IntentRow::from_ticket(&intent), commands: vec![command],
        streams: vec![], questions: vec![], next_before: None, problem: None, runner_offline: false,
        integration: None, review_outcomes: Default::default(),
    })));
    let mut ended = source.clone();
    ended.state = CommandState::Succeeded;
    ended.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::WaitingAcceptance;
    assert!(working(&mut app), "Acceptance must not merely hide a genuinely active native turn");
    app.backend.emit_for_test(refresh(ended));
    app.receive();
    assert_eq!(viewed_execution(app.snapshot.as_ref().unwrap(), source.session_root(), Some(source.id))
        .unwrap().state, CommandState::Succeeded);
    assert!(!working(&mut app), "The terminal execution must stop the composer animation");
    // A delayed active response must not revive an immutable terminal run.
    app.backend.emit_for_test(refresh(source.clone()));
    app.receive();
    assert_eq!(app.tabs[0].phase_commands[&source.id].state, CommandState::Succeeded);
    assert_eq!(app.snapshot.as_ref().unwrap().commands[0].state, CommandState::Succeeded);
}

#[test]
fn intent_tabs_keep_empty_phases_visible_and_disabled() {
    for draft in [false, true] {
        let mut app = crate::tests::fixture();
        let ticket = app.snapshot.as_ref().unwrap().tickets[0].id;
        let source = app.snapshot.as_ref().unwrap().commands[0].clone();
        app.view_intent(ticket);
        app.tabs[0].phase_commands.clear();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        snapshot.tickets[0].execution_command = None;
        snapshot.tickets[0].draft = draft;
        snapshot.tickets[0].status = if draft { TicketState::Draft } else { TicketState::Ready };
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
        for role in ["Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"] {
            let rect = ctx.data(|data| data.get_temp::<egui::Rect>(
                egui::Id::new(("test-session-role", role)))).expect(role);
            let enabled = ctx.data(|data| data.get_temp::<bool>(
                egui::Id::new(("test-session-role-enabled", role)))).expect(role);
            assert!(rect.is_positive(), "{role}");
            assert_eq!(enabled, !draft && role == "Orchestrator", "{role}");
        }
        if !draft {
            app.tabs[0].remember_phases([source]);
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
            for role in ["Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"] {
                let enabled = ctx.data(|data| data.get_temp::<bool>(
                    egui::Id::new(("test-session-role-enabled", role)))).expect(role);
                assert_eq!(enabled, matches!(role, "Orchestrator" | "Implementer"), "{role}");
            }
        }
    }
}

#[test]
fn phase_refresh_restores_implementer_tab_and_cache_keeps_each_role() {
    let mut app = crate::tests::fixture();
    let original = app.snapshot.as_ref().unwrap().as_ref().clone();
    let source = original.commands[0].clone();
    let intent = &original.tickets[0];
    app.view_intent(intent.id);
    let mut merger = source.clone();
    merger.id = CommandId::new();
    merger.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    merger.agent_spec.as_mut().unwrap().prompt = format!("{DIRECT_MERGE_PREFIX}{}", source.id);
    app.tabs[0].root = merger.id;
    app.tabs[0].selected_execution = Some(merger.id);
    app.tabs[0].phase_commands.clear();
    app.tabs[0].remember_phases([merger.clone()]);
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands = vec![merger.clone()];
    app.backend.emit_for_test(Event::IntentPhaseRefresh(intent.id, Ok(Box::new(desktop_reads::IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        intent: desktop_reads::IntentRow::from_ticket(intent),
        commands: vec![source.clone(), merger.clone()], streams: original.streams,
        questions: vec![], next_before: None, problem: None, runner_offline: false,
        integration: None, review_outcomes: Default::default(),
    }))));
    app.receive();
    assert!(app.tabs[0].phase_commands.contains_key(&source.id));
    for i in 0..60 {
        let mut turn = merger.clone();
        turn.id = CommandId::new();
        turn.created_unix_ms += i + 1;
        app.tabs[0].remember_phases([turn]);
    }
    assert_eq!(app.tabs[0].phase_commands.len(), 50);
    assert!(app.tabs[0].phase_commands.contains_key(&source.id));
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
    assert!(ctx.data(|data| data.get_temp::<egui::Rect>(
        egui::Id::new(("test-session-role", "Implementer")))).is_some());
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    app.switch_intent_run(0, &snapshot, intent.id, &source);
    assert_eq!(app.tabs[0].root, source.session_root());
    assert_eq!(app.tabs[0].selected_execution, Some(source.id));
}

#[test]
fn compact_poll_preserves_answer_receipts_and_rejects_stale_question_details() {
    let mut app=crate::tests::fixture();
    let mut compact=app.snapshot.as_ref().unwrap().as_ref().clone();
    let root=compact.commands[0].session_root();
    app.open_session(compact.projects[0].id,root);
    let old=compact.questions[0].clone();
    app.tabs[0].remember_question(&old);
    let mut answered=old.clone();
    answered.state=QuestionState::Answered;
    answered.update_seq.0+=1;
    answered.answer=Some(serde_json::json!({"color":"blue"}));
    // This is the state after a successful answer receipt, before a poll.
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).questions[0]=answered.clone();
    compact.questions.clear();
    app.backend.emit_for_test(Event::Snapshot(Ok(compact)));
    app.receive();
    assert_eq!(app.tabs[0].question_details[&old.id],answered);
    app.tabs[0].remember_question(&old);
    assert_eq!(app.tabs[0].question_details[&old.id],answered);
    let rows=crate::conversation::transcript_rows_with_history(vec![],app.snapshot.as_deref(),
        root,None,&app.tabs[0].question_details);
    assert!(rows.iter().any(|row|matches!(row,crate::conversation::TranscriptRow::Question(q)
        if q.id==answered.id && q.answer==answered.answer && q.state==QuestionState::Answered)));
}

#[test]
fn pending_discussion_continuation_opens_existing_history_without_runner_progress() {
    let mut app=crate::tests::fixture();
    let mut context=app.snapshot.as_ref().unwrap().as_ref().clone();
    context.server_capabilities.push(desktop_reads::CAPABILITY.into());
    context.questions.clear();
    let root=context.commands[0].id;
    context.commands[0].state=CommandState::Succeeded;
    let mut pending=context.commands[0].clone();
    pending.id=CommandId::new();
    pending.state=CommandState::Pending;
    pending.created_unix_ms+=1;
    pending.agent_progress=None;
    pending.result=None;
    let spec=pending.agent_spec.as_mut().unwrap();
    spec.read_only=true;
    spec.discussion=true;
    spec.manual_turn=true;
    spec.continuation=Some(SessionContinuation {root_command_id:root,previous_command_id:root});
    spec.prompt="Kann das jetzt umgesetzt werden?".into();
    let pending_id=pending.id;
    context.commands.push(pending);
    let intent=&mut context.tickets[0];
    intent.status=TicketState::DiscussionPreparing;
    intent.execution_command=Some(pending_id);
    let id=intent.id;
    let mut list=context.clone();
    list.commands.retain(|c|c.id==pending_id);
    app.snapshot=Some(std::sync::Arc::new(list));
    app.view_intent(id);
    app.backend.emit_for_test(Event::IntentContext(id,Ok(desktop_reads::IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        review_outcomes: Default::default(),
        integration:None,
        intent:desktop_reads::IntentRow::from_ticket(&context.tickets[0]),commands:context.commands.clone(),
        streams:context.streams.clone(),questions:vec![],next_before:None, problem:None, runner_offline:false,
    })));
    app.backend.emit_for_test(Event::SessionContext(root,None,Ok(desktop_reads::SessionContext {
        workspaces: Default::default(),
        commands:context.commands,streams:context.streams,questions:vec![],next_before:None,
    })));
    app.receive();
    assert_eq!(app.tabs.len(),1);
    let tab=&app.tabs[0];
    assert_eq!(tab.root,root,"A queued continuation must not open an empty Intent placeholder");
    assert!(!tab.awaiting_session);
    assert_eq!(tab.selected_execution,Some(pending_id));
    assert_eq!(tab.archive_sources(app.snapshot.as_ref().unwrap()),vec![root]);
    app.poll_tabs();
    let (request,mode)=app.tabs[0].loading[&root];
    assert_eq!(mode,ArchiveRead::Latest);
    app.backend.emit_for_test(Event::Archive(root,request,mode,Ok(Box::new(ArchiveWindow {
        status:None,
        entries:vec![ArchivedMessage {sequence:40,sample_revision:1,captured_unix_ms:1,
            message:serde_json::json!({"id":"previous-answer","type":"assistant","text":"Bisherige Diskussion"})}],
        positions:BTreeMap::from([(40,40)]),next_after:40,next_before:Some(40),
        latest_sequence:40,more_newer:false,
    }))));
    app.receive();
    assert_eq!(app.tabs[0].archives[&root].len(),1);
    assert_eq!(app.tabs[0].older_archive(app.snapshot.as_ref().unwrap()),Some((root,Some(40))));
    let ctx=app.backend.context().clone();
    for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
        let mut text=Vec::new();
        for _ in 0..3 {
            let output=ctx.run(egui::RawInput {
                screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                ..Default::default()
            },|ctx|app.draw_shell(ctx));
            text.clear();
            for shape in output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
        }
        assert!(text.iter().any(|line|line.contains("Bisherige Diskussion")),
            "The existing discussion must actually be visible at {size:?}");
    }
    assert!(app.settings.pending.is_empty(),"Reading history must not replay or approve the prompt");
    let snapshot=app.snapshot.as_ref().unwrap();
    let queued=snapshot.commands.iter().find(|c|c.id==pending_id).unwrap();
    assert_eq!(queued.state,CommandState::Pending);
    assert!(queued.agent_spec.as_ref().is_some_and(|s|s.discussion&&s.read_only));
}

#[test]
fn indexed_intent_opens_before_targeted_context_and_survives_small_state_updates() {
    let mut app=crate::tests::fixture();
    let original=app.snapshot.as_ref().unwrap().as_ref().clone();
    let id=original.tickets[0].id;
    let root=original.commands[0].session_root();
    let mut list=original.clone();
    list.server_capabilities.push(desktop_reads::CAPABILITY.into());
    list.payloads_deferred=true;
    list.tickets[0].description="Only a list preview".into();
    list.commands.clear();list.streams.clear();list.questions.clear();
    app.tabs.clear();app.active_tab=0;
    app.snapshot=Some(std::sync::Arc::new(list.clone()));
    app.view_intent(id);
    assert!(app.intent_context_pending.contains(&id));
    assert_eq!(app.tabs.len(),1,"Navigation must not wait for the context response");
    assert!(!app.indexed_contexts.contains(&id),"A list row is not loaded context");
    assert_eq!(app.active_tab,1);
    app.backend.emit_for_test(Event::IntentContext(id,Ok(desktop_reads::IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        review_outcomes: Default::default(),
        integration:None,
        intent:desktop_reads::IntentRow::from_ticket(&original.tickets[0]),commands:original.commands,
        streams:original.streams,questions:original.questions,next_before:Some(100), problem:None, runner_offline:false,
    })));
    app.receive();
    assert_eq!(app.tabs.len(),1);
    assert_eq!(app.tabs[0].intent,Some(id));
    assert_eq!(app.tabs[0].root,root);
    assert_eq!(app.intent_context_next.get(&id),Some(&100));
    list.tickets.clear();
    app.backend.emit_for_test(Event::Snapshot(Ok(list)));
    app.receive();
    let snapshot=app.snapshot.as_ref().unwrap();
    assert!(snapshot.tickets.iter().any(|ticket|ticket.id==id));
    assert!(snapshot.commands.iter().any(|command|command.session_root()==root));
}

#[test]
fn acceptance_intent_opens_from_overview_when_phase_context_fails() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(desktop_reads::CAPABILITY.into());
    snapshot.payloads_deferred = true;
    snapshot.tickets[0].status = TicketState::WaitingAcceptance;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    snapshot.questions.clear();
    let id = snapshot.tickets[0].id;
    let root = snapshot.commands[0].session_root();

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1340.0, 900.0))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..3 { draw(&mut app, vec![]); }
    let card = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
    draw(&mut app, crate::tests::click_events(card.center()));
    assert_eq!(app.active_tab,1,"The click frame already selects the destination");
    assert!(app.intent_context_pending.contains(&id));
    app.backend.emit_for_test(Event::IntentContext(id, Err("Request timed out".into())));
    app.receive();

    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[0].intent, Some(id));
    assert_eq!(app.tabs[0].root, root);
    assert!(!app.tabs[0].awaiting_session);
    assert!(!app.intent_context_pending.contains(&id));
    assert!(!app.indexed_contexts.contains(&id), "A partial view must not prevent a retry");
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading[&root].1, ArchiveRead::Latest);
}

#[test]
fn failed_intent_context_does_not_open_a_different_explicit_execution() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(desktop_reads::CAPABILITY.into());
    let id = snapshot.tickets[0].id;

    app.view_intent_run(id, Some(CommandId::new()));
    app.backend.emit_for_test(Event::IntentContext(id, Err("Request timed out".into())));
    app.receive();

    assert_eq!(app.tabs.len(),1);
    assert_eq!(app.tabs[0].intent,Some(id));
    assert!(app.tabs[0].awaiting_session);
    assert!(app.intent_context_errors.contains_key(&id));
}

#[test]
fn completed_reviewer_from_compact_poll_remains_selectable_in_opencode() {
    let mut app = crate::tests::fixture();
    let original = app.snapshot.as_deref().unwrap().clone();
    let intent = &original.tickets[0];
    let implementation = &original.commands[0];
    let mut compact = original.clone();
    compact.questions.clear();
    compact.server_capabilities.push(desktop_reads::CAPABILITY.into());
    app.snapshot = Some(std::sync::Arc::new(compact.clone()));
    app.view_intent_run(intent.id, Some(implementation.id));
    app.backend.emit_for_test(Event::IntentContext(intent.id, Ok(desktop_reads::IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        review_outcomes: Default::default(),
        integration:None,
        intent: desktop_reads::IntentRow::from_ticket(intent), commands: compact.commands.clone(),
        streams: compact.streams.clone(), questions: vec![], next_before: None, problem:None, runner_offline:false,
    })));
    app.receive();
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(implementation.id));

    let mut review = implementation.clone();
    review.id = CommandId::new();
    review.created_unix_ms += 1;
    review.state = CommandState::Succeeded;
    review.agent_progress = None;
    let mut controller = original.streams.iter().find(|s| s.id == implementation.stream_id).unwrap().clone();
    controller.id = StreamId::new();
    controller.ticket_ids.clear();
    review.stream_id = controller.id;
    let spec = review.agent_spec.as_mut().unwrap();
    spec.role = "reviewer".into();
    spec.read_only = true;
    spec.review_of = Some(intent.id);
    spec.review_source = Some(implementation.id);
    let mut with_review = compact.clone();
    with_review.streams.push(controller);
    with_review.commands.push(review.clone());
    app.backend.emit_for_test(Event::Snapshot(Ok(with_review)));
    app.receive();
    app.backend.emit_for_test(Event::Snapshot(Ok(compact)));
    app.receive();

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = draw(&mut app, vec![]);
    let mut text = Vec::new();
    for shape in draw(&mut app, vec![]).shapes { crate::tests::shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == "Reviewer"));
    let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", "Reviewer")))).unwrap();
    let _ = draw(&mut app, crate::tests::click_events(rect.center()));
    assert_eq!(app.tabs.len(), 1);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.intent, Some(intent.id));
    assert_eq!(tab.root, review.session_root());
    // The Reviewer phase opens its whole session, so follow-up reviews
    // are visible instead of filtering the transcript to a single turn.
    assert_eq!(tab.selected_execution, None);
}

#[test]
fn indexed_list_preview_without_attachments_still_requires_full_intent_read() {
    let mut app=crate::tests::fixture();
    let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(desktop_reads::CAPABILITY.into());
    snapshot.payloads_deferred=true;
    let ticket=snapshot.tickets[0].clone();
    assert!(app.task_data(&ticket).is_none());
    assert!(app.task_loading.contains_key(&ticket.id));
    assert!(!app.task_payloads.contains_key(&ticket.id));
}
