#[test]
fn unreachable_publication_runner_has_short_pill_and_full_blocker_not_git_activity() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    s.questions.clear();
    s.tickets[0].status = TicketState::IntegrationQueued;
    s.tickets[0].key = "YOLO-707".into();
    s.tickets[0].state_changed_unix_ms = 1_000_000;
    s.runners[0].name = "Windows".into();
    s.runners[0].connection = ConnectionState::Unreachable;
    let source = s.commands[0].id;
    s.commands[0].state = CommandState::Succeeded;
    let mut publication = s.commands[0].clone();
    publication.id = CommandId::new();
    publication.state = CommandState::Accepted;
    let spec = publication.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
    s.tickets[0].execution_command = Some(publication.id);
    s.commands.push(publication);
    // The transcript still belongs to the source, not the live merger.
    assert_eq!(current_intent_run(&s, &s.tickets[0]).unwrap().id, source);
    let tile = card(&s, &s.tickets[0]);
    let detail = "Wartet auf Runner „Windows (offline)“ – nicht erreichbar. Review freigegeben; Integration ausstehend.";
    assert_eq!(tile.status_label(&s), "Wartet auf Runner");
    assert_eq!(intent_status_description(&s, &s.tickets[0]), detail);
    assert_eq!(tile.stage, Stage::Validation);
    assert!(!tile.active && !tile.working);
    assert_eq!(tile.status_gear_angle(true, 300), None);
    assert_eq!(tile.merge_activity(), None);
    assert_eq!(tile.attention_at(1_000_001), FactoryAttention::WaitingNormal);
    assert_eq!(tile.attention_at(1_060_000), FactoryAttention::Waiting);

    for width in [240.0, 480.0] {
        let mut bounds = Rect::NOTHING;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                bounds = Rect::from_min_size(ui.cursor().min, egui::vec2(width, card_height(ui, &tile, width)));
                draw_card(ui, &s, &tile, &[], bounds, width, None, None, true, 0);
            });
        });
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == detail => Some(text),
            _ => None,
        }).expect("full blocker is visible on the card, not only in its tooltip");
        assert!(!text.galley.elided);
        assert!(text.pos.x + text.galley.size().x <= bounds.right() - CARD_INSET + 0.1);
        assert!(text.pos.y + text.galley.size().y <= bounds.bottom() - 28.0);
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text.contains("Git prüft die Übernahme"))));
    }
    let mut other = s.runners[0].clone();
    other.id = RunnerId::new();
    other.connection = ConnectionState::Online;
    s.commands[0].runner_id = other.id;
    s.commands[0].state = CommandState::Accepted;
    s.runners.push(other);
    assert_eq!(task_display_status(&s, &s.tickets[0]), crate::tr!("Wartet auf Runner"),
        "a reused source session does not own the publication's placement");
    s.commands[0].state = CommandState::Succeeded;
    s.runners[0].connection = ConnectionState::Online;
    assert_eq!(task_display_status(&s, &s.tickets[0]), TicketState::IntegrationQueued.label_de());
    assert!(crate::model::intent_runner_wait_description(&s, &s.tickets[0]).is_none());
    s.runners[0].connection = ConnectionState::Unreachable;
    for status in [TicketState::InternalFailure, TicketState::ImplementationNeedsReply,
        TicketState::WaitingAcceptance, TicketState::Cancelled] {
        s.tickets[0].status = status;
        assert_eq!(task_display_status(&s, &s.tickets[0]), status.label_de());
    }
    s.tickets[0].status = TicketState::IntegrationQueued;
    s.commands[1].state = CommandState::Succeeded;
    assert!(crate::model::intent_waiting_runner(&s, &s.tickets[0]).is_none());
}

#[test]
fn publication_and_snapshot_recovery_stay_in_validation() {
    let mut snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
    snapshot.tickets[0].status = TicketState::IntegrationQueued;
    snapshot.tickets[0].execution_command = Some(snapshot.commands[0].id);
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.commands[0].agent_progress = None;
    snapshot.questions.clear();
    snapshot.commands[0].agent_spec.as_mut().unwrap().role = APPROVED_PUBLICATION_ROLE.into();
    let tile = card(&snapshot, &snapshot.tickets[0]);
    assert_eq!(tile.stage, Stage::Validation);
    assert_eq!(tile.status_label(&snapshot), TicketState::IntegrationQueued.label_de());

    snapshot.commands[0].agent_spec.as_mut().unwrap().role.clear();
    snapshot.commands[0].state = CommandState::Succeeded;
    let command = &mut snapshot.commands[0];
    command.result = Some(CommandOutput::Agent { agent: AgentProgress {
        session_id: command.session_id(),
        message_id: agent_message_id(command.id),
        phase: AgentPhase::Succeeded,
        summary: PUBLICATION_BLOCKED_PREFIX.into(),
    }});
    snapshot.tickets[0].routing_note = INTEGRATION_RETRY_NOTE.into();
    snapshot.tickets[0].status = TicketState::IntegrationRetry;
    let tile = card(&snapshot, &snapshot.tickets[0]);
    assert_eq!(tile.stage, Stage::Validation);
    assert!(tile.failure.is_none());
    assert_eq!(tile.status_label(&snapshot), TicketState::IntegrationRetry.label_de());

    snapshot.tickets[0].routing_note = SNAPSHOT_RETRY_NOTE.into();
    snapshot.tickets[0].status = TicketState::SnapshotRetry;
    let tile = card(&snapshot, &snapshot.tickets[0]);
    assert_eq!(tile.stage, Stage::Validation);
    assert!(tile.failure.is_none());
    assert!(!tile.working);
    assert_eq!(tile.status(&snapshot), TicketState::SnapshotRetry.label_de());
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    assert_eq!(card(&snapshot, &snapshot.tickets[0]).stage, Stage::Routing);
    snapshot.tickets[0].status = TicketState::Validating;
    snapshot.tickets[0].routing_note.clear();
    if let Some(CommandOutput::Agent { agent }) = &mut snapshot.commands[0].result {
        agent.summary = PUBLICATION_PREPARED_PREFIX.into();
    }
    assert_eq!(card(&snapshot, &snapshot.tickets[0]).stage, Stage::Validation);
}

fn complete(s: &mut Snapshot) {
    s.questions.clear();
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    s.tickets[0].status = TicketState::Done;
}

#[test]
fn completed_diagnosis_reaches_results_even_when_its_session_has_new_work() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    complete(&mut s);
    let command = &mut s.commands[0];
    command.workspace_spec = Some(WorkspaceSpec {
        setup: Some(ProjectSetup {
            repository_source: "/repo".into(), runner_id: command.runner_id,
            repository_path: String::new(), service_registration: String::new(), harness: None,
        }),
        target_git: None, checkpoint: None, project_id: s.tickets[0].project_id,
        branch: "factory/test".into(), base_branch: "main".into(),
    });
    command.result = Some(CommandOutput::Agent { agent: AgentProgress {
        summary: PUBLICATION_PREPARED_PREFIX.into(), ..command.agent_progress.clone().unwrap()
    }});
    let source = command.id;
    assert!(command_publication_unconfirmed(command));
    s.tickets[0].execution_command = Some(source);
    for later_work in [false, true] {
        if later_work {
            let mut next = s.commands[0].clone();
            next.id = CommandId::new();
            next.state = CommandState::Accepted;
            next.result = None;
            next.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
            next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
                root_command_id: source, previous_command_id: source,
            });
            let mut ticket = s.tickets[0].clone();
            ticket.id = TicketId::new();
            ticket.status = TicketState::InProgress;
            ticket.execution_command = Some(next.id);
            s.commands.push(next);
            s.tickets.push(ticket);
        }
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Result);
        assert!(tile.success);
        assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
    }
}

#[test]
fn reopened_discussion_is_in_the_implementer_column_before_runner_assignment() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.commands.clear();
    let ticket = &mut s.tickets[0];
    ticket.status = TicketState::DiscussionQueued;
    ticket.execution_command = None;
    ticket.routing_note = factory_protocol::DISCUSSION_OPEN_NOTE.into();
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
}

#[test]
fn discussion_handoff_stays_in_implementation_during_startup() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].status = TicketState::InProgress;
    s.tickets[0].routing_note = factory_protocol::IMPLEMENT_DISCUSSION.into();
    s.tickets[0].execution_command = Some(s.commands[0].id);
    for (kind, state, status) in [
        (CommandKind::PrepareWorkspace, CommandState::Pending, TicketState::ImplementationPreparing),
        (CommandKind::PrepareWorkspace, CommandState::Succeeded, TicketState::ImplementationPreparing),
        (CommandKind::RunAgent, CommandState::Pending, TicketState::ImplementationStarting),
        (CommandKind::RunAgent, CommandState::Accepted, TicketState::InProgress),
    ] {
        s.commands[0].kind = kind;
        s.commands[0].state = state;
        s.tickets[0].status = status;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Execution);
        assert_eq!(tile.status(&s), status.label_de());
    }
}

#[test]
fn stage_mapping_uses_real_assignments_and_preserves_question_and_error_locations() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    let c = card(&s, &s.tickets[0]);
    assert_eq!(c.stage, Stage::Execution);
    assert!(c.waiting && !c.active);
    assert_eq!(c.status(&s), TicketState::ImplementationNeedsReply.label_de());
    s.questions.clear();
    s.tickets[0].status = TicketState::InProgress;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert!(card(&s, &s.tickets[0]).active);
    s.commands[0].state = CommandState::Pending;
    s.tickets[0].status = TicketState::ImplementationQueued;
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
    assert!(!card(&s, &s.tickets[0]).active);
    s.commands[0].state = CommandState::Failed;
    s.tickets[0].status = TicketState::HandoffBlocked;
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
    assert_eq!(card(&s, &s.tickets[0]).failure, Some(TicketState::HandoffBlocked.label_de()));
    s.commands[0].kind = CommandKind::PrepareWorkspace;
    s.tickets[0].status = TicketState::DispatchBlocked;
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
    s.tickets[0].draft = true;
    s.tickets[0].status = TicketState::Draft;
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
    assert!(!card(&s, &s.tickets[0]).active);
}

#[test]
fn pending_merger_stays_in_validation_and_names_the_missing_runner_capability() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.questions.clear();
    let c = &mut s.commands[0];
    c.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    c.state = CommandState::Pending;
    s.tickets[0].execution_command = Some(c.id);
    s.tickets[0].status = TicketState::IntegrationQueued;
    let flow = FlowState::default();
    let lane = lanes(&s, &flow, None).into_iter().find(|lane| lane.stage == Stage::Validation).unwrap();
    assert_eq!(lane.cards.len(), 1);
    assert_eq!(crate::model::merger_pending_status(&s, &s.commands[0]), Some(crate::tr!("Runner unterstützt Merger nicht")));
    drop(lane);
    s.runners[0].capabilities.push(MERGER_CAPABILITY.into());
    let queued = card(&s, &s.tickets[0]);
    assert_eq!(queued.status_label(&s), TicketState::IntegrationQueued.label_de());
    assert_eq!(queued.color(&s), AMBER);
    let project = s.tickets[0].project_id;
    // The Intents navigation counts drafts only, not queued integrations.
    assert_eq!(crate::views::project_navigation_badges(&s, project, Page::Tasks),
        (vec![], String::new()));
    assert_eq!(crate::views::project_navigation_badges(&s, project, Page::Merger).0,
        [(1, AMBER)]);
}

#[test]
fn manually_completed_intent_leaves_validation_without_resolving_its_shared_stream() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    s.commands[0].state = CommandState::Failed;
    s.tickets[0].status = TicketState::MergerExhausted;
    let mut other = s.tickets[0].clone();
    other.id = TicketId::new();
    let completed = s.tickets[0].id;
    let still_blocked = other.id;
    s.streams[0].ticket_ids.push(other.id);
    s.tickets.push(other);
    let mut flow = FlowState::default();
    assert_eq!(lanes(&s, &flow, None)[Stage::Validation as usize].cards.len(), 2);

    s.tickets[0].status = TicketState::TargetMainConfirmed;
    s.tickets[0].state_changed_unix_ms = 200_000;
    flow.observe("test", &s, true, 200_000);
    let visible = lanes(&s, &flow, None);
    let blocked = &visible[Stage::Validation as usize].cards;
    assert_eq!(blocked.len(), 1);
    assert_eq!(blocked[0].ticket.id, still_blocked);
    let done = &visible[Stage::Result as usize].cards;
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].ticket.id, completed);
    let result = card(&s, &s.tickets[0]);
    assert_eq!(result.stage, Stage::Result);
    assert!(result.success && result.failure.is_none() && !result.waiting && !result.active);
    assert_eq!(result.color(&s), crate::app::PURPLE);
    let archived = Default::default();
    assert!(crate::model::session_archived_for_page(&s, &s.commands[0], Page::Merger, 0, &archived));
    assert_eq!(s.commands[0].state, CommandState::Failed);
}

#[test]
fn completed_diagnosis_reaches_results_without_workspace_publication() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    complete(&mut s);
    let command = &mut s.commands[0];
    command.workspace_spec = Some(WorkspaceSpec {
        setup: Some(ProjectSetup {
            repository_source: "/repo".into(),
            runner_id: command.runner_id,
            repository_path: String::new(),
            service_registration: String::new(),
            harness: None,
        }),
        target_git: None,
        checkpoint: None,
        project_id: s.tickets[0].project_id,
        branch: "factory/test".into(),
        base_branch: "main".into(),
    });
    command.result = Some(CommandOutput::Agent { agent: AgentProgress {
        summary: PUBLICATION_PREPARED_PREFIX.into(),
        ..command.agent_progress.clone().unwrap()
    }});
    assert!(command_publication_unconfirmed(command));
    s.tickets[0].execution_command = Some(command.id);
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Result);
    assert!(tile.success);
}

#[test]
fn validation_and_priority_rework_keep_successful_executor_out_of_results() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    complete(&mut s);
    for (status, expected) in [(TicketState::Validating, Stage::Validation),
        (TicketState::ReworkQueued, Stage::Routing), (TicketState::Done, Stage::Result)] {
        s.tickets[0].status = status;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, expected);
        assert_eq!(tile.success, status == TicketState::Done);
    }
}

#[test]
fn finalizing_stays_blue_in_execution_until_factory_confirms_success() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Finalizing;
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Execution);
    assert_eq!(tile.status(&s), TicketState::InProgress.label_de());
    assert_eq!(tile.color(&s), BLUE);
    assert!(!tile.success);

    s.questions.clear();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Unknown;
    s.tickets[0].status = TicketState::ImplementationWaitingRunner;
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.status(&s), TicketState::ImplementationWaitingRunner.label_de());
    assert_eq!(tile.color(&s), AMBER);

    complete(&mut s);
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Result);
    assert!(tile.success);
}

#[test]
fn queued_intent_stays_in_orchestrator_when_waiting_for_session() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.commands.clear();
    s.questions.clear();
    s.tickets[0].status = TicketState::Backlog;
    s.tickets[0].execution_command = None;
    s.tickets[0].routing_note = "Wartet auf Orchestrator".into();
    let flow = FlowState::default();
    let visible = lanes(&s, &flow, None);
    let queued = &visible[Stage::Routing as usize].cards;
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].status_label(&s), crate::tr!("Eingereiht"));

    for note in [
        "Orchestrator: vorhandene Session. Passende Vorarbeit",
        "Wartet auf erfolgreichen Abschluss der ausgewaehlten Session",
        "Session wartet auf Abschluss/Archiv",
        "Fortsetzung wartet auf Tokenbudget",
    ] {
        s.tickets[0].routing_note = note.into();
        s.tickets[0].status = TicketState::WaitingSession;
        let visible = lanes(&s, &flow, None);
        let [tile] = visible[Stage::Routing as usize].cards.as_slice() else {
            panic!("{note}: expected one Orchestrator card");
        };
        assert_eq!(tile.ticket.id, s.tickets[0].id);
        assert_eq!(tile.status(&s), TicketState::WaitingSession.label_de());
        assert!(!tile.active);
    }
}

#[test]
fn opencode_initialization_replaces_implementation_pill_in_orchestrator() {
    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.commands[0].state = CommandState::Pending;
    s.commands[0].agent_progress = None;
    s.tickets[0].status = TicketState::DispatchPreparing;
    s.runners[0].opencode = OpenCodeStatus::Unavailable;
    let tile = card(s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Routing);
    assert_eq!(tile.color(s), BLUE);

    app.set_page(Page::Overview);
    let output = frame(&mut app, egui::vec2(1800.0, 1000.0), vec![]);
    let mut text = Vec::new();
    for shape in &output.shapes {
        crate::tests::shape_text(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|text| text == TicketState::DispatchPreparing.label_de()));
    assert!(!text.iter().any(|text| text == crate::tr!("Implementieren")));

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.runners[0].opencode = OpenCodeStatus::Ready { version: "test".into() };
    assert_eq!(card(s, &s.tickets[0]).status_label(s), TicketState::DispatchPreparing.label_de());
    s.runners[0].opencode = OpenCodeStatus::Unavailable;
    s.runners[0].connection = ConnectionState::Unreachable;
    assert_eq!(card(s, &s.tickets[0]).status_label(s), crate::tr!("Wartet auf Runner"));
    assert!(!card(s, &s.tickets[0]).working);
    assert_eq!(card(s, &s.tickets[0]).stage, Stage::Routing);
}

#[test]
fn opencode_initialization_uses_the_linked_orchestrator_run() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.tickets[0].status = TicketState::Ready;
    s.tickets[0].execution_command = None;
    s.streams[0].ticket_ids.clear();
    s.intent_routing_commands.insert(s.tickets[0].id, s.commands[0].id);
    s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
    let progress = s.commands[0].agent_progress.as_mut().unwrap();
    progress.phase = AgentPhase::Unknown;
    progress.summary = "Supported OpenCode service unavailable; no external write attempted".into();
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Routing);
    assert_eq!(tile.status_label(&s), TicketState::Ready.label_de());

    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.runners[0].opencode = OpenCodeStatus::Unavailable;
    s.tickets[0].status = TicketState::Dispatching;
    assert_eq!(card(&s, &s.tickets[0]).status_label(&s), TicketState::Dispatching.label_de());
}

#[test]
fn session_wait_is_yellow_in_intent_details_and_overview() {
    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.commands.clear();
    s.questions.clear();
    let ticket = &mut s.tickets[0];
    ticket.status = TicketState::WaitingSession;
    ticket.execution_command = None;
    ticket.routing_note = "Wartet auf erfolgreichen Abschluss der ausgewählten Session".into();
    let id = ticket.id;

    let label = TicketState::WaitingSession.label_de();
    let size = egui::vec2(1800.0, 1000.0);
    for (page, fill) in [(Page::Tasks, design::pill_fill(AMBER)),
        (Page::Overview, design::pill_fill(AMBER))] {
        app.set_page(page);
        if page == Page::Tasks {
            app.detail = Some(id);
        }
        let output = frame(&mut app, size, vec![]);
        let mut text = Vec::new();
        for shape in &output.shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|text| text == label), "{page:?}");
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Rect(rect) => rect.fill == fill,
            _ => false,
        }), "{page:?} must render the expected status pill color");
    }
}

#[test]
fn background_execution_does_not_light_up_routing() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let project = Some(s.tickets[0].project_id);
    s.questions.clear();
    s.tickets.clear();
    s.streams[0].ticket_ids.clear();
    let command = &mut s.commands[0];
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert!(!orchestration_active(&s, project));

    s.commands[0].agent_spec.as_mut().unwrap().role = "supervisor".into();
    assert!(!orchestration_active(&s, project));
    s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
    assert!(orchestration_active(&s, project));

    s.commands[0].kind = CommandKind::PrepareWorkspace;
    s.commands[0].agent_progress = None;
    s.streams[0].goal = "Orchestrator".into();
    assert!(orchestration_active(&s, project));
}

#[test]
fn status_gear_follows_agent_activity_across_execution_and_validation() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.questions.clear();
    for phase in [AgentPhase::Starting, AgentPhase::Running, AgentPhase::Finalizing] {
        s.commands[0].agent_progress.as_mut().unwrap().phase = phase;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.starting_execution(), phase == AgentPhase::Starting);
        assert_eq!(tile.color(&s), BLUE);
        assert_eq!(tile.status_gear_angle(true, 300), Some(std::f32::consts::FRAC_PI_4));
        assert_eq!(tile.status_gear_angle(false, 300), Some(0.0));
    }
    for (phase,state) in [(AgentPhase::WaitingInput,TicketState::ImplementationNeedsReply),
        (AgentPhase::Unknown,TicketState::ImplementationWaitingRunner),
        (AgentPhase::Succeeded,TicketState::WaitingAcceptance)] {
        s.commands[0].agent_progress.as_mut().unwrap().phase = phase;
        s.tickets[0].status = state;
        assert_eq!(card(&s, &s.tickets[0]).status_gear_angle(true, 300), None);
    }

    s.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    s.tickets[0].status = TicketState::IntegrationRetry;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Validation);
    assert_eq!(tile.status_gear_angle(true, 300), Some(std::f32::consts::FRAC_PI_4));
}

#[test]
fn untitled_submitted_intent_animates_only_when_the_factory_starts_work() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.commands.clear();
    s.tickets[0].execution_command = None;
    s.tickets[0].prompt = Some("Test prompt".into());
    for state in [TicketState::DispatchPreparing, TicketState::Dispatching] {
        s.tickets[0].status = state;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), crate::tr!("Analysiere Intent"));
        assert!(tile.active && tile.working);
        assert_eq!(tile.status_gear_angle(true, 300), Some(std::f32::consts::FRAC_PI_4));
        assert_ne!(tile.status_gear_angle(true, 600), tile.status_gear_angle(true, 300));
    }
    for state in [TicketState::Backlog, TicketState::Ready, TicketState::Draft, TicketState::WaitingRunner, TicketState::DispatchBlocked] {
        s.tickets[0].status = state;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), crate::model::task_status(&s, &s.tickets[0]));
        assert_eq!(tile.status_gear_angle(true, 300), None);
    }
    s.tickets[0].status = TicketState::Backlog;
    s.tickets[0].intent_title = Some("Generated title".into());
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.status(&s), crate::model::task_status(&s, &s.tickets[0]));
    assert_eq!(tile.status_gear_angle(true, 300), None);
}

#[test]
fn canonical_wait_does_not_inherit_active_work_from_an_old_command() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.commands[0].state = CommandState::Accepted;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    for &state in TicketState::ALL.iter().filter(|state| state.pill_status() == "technical") {
        s.tickets[0].status = state;
        s.tickets[0].state_changed_unix_ms = now_ms();
        let tile = card(&s, &s.tickets[0]);
        assert!(!tile.working && !tile.active, "{state:?}");
        assert_eq!(tile.color(&s), BLUE, "{state:?}");
        assert_eq!(tile.status_gear_angle(true, 300), None);
        assert!(!state.milestone_working(), "{state:?}");
    }
}

#[test]
fn queued_intents_are_yellow_and_active_orchestration_gets_a_gear() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.streams[0].ticket_ids.clear();
    s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].execution_command = None;
    s.tickets[0].status = TicketState::Ready;
    for (note, status) in [
        ("Session wartet auf freien Platz", TicketState::WaitingSession),
        ("Wartet auf verfügbaren Runner", TicketState::WaitingRunner),
        ("Wartet auf laufenden Orchestrator", TicketState::Backlog),
    ] {
        s.tickets[0].routing_note = note.into();
        s.tickets[0].status = status;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), status.label_de());
        assert_eq!(tile.color(&s), crate::views::intent_pill_color(status));
        assert!(tile.status_gear_angle(true, 300).is_none());
    }
    s.tickets[0].routing_note = "Orchestrator entscheidet ueber die Session".into();
    s.tickets[0].status = TicketState::Dispatching;
    s.intent_routing_commands.insert(s.tickets[0].id, s.commands[0].id);
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.status(&s), crate::tr!("Analysiere Intent"));
    assert!(tile.status_gear_angle(true, 300).is_some());
    s.commands[0].state = CommandState::Pending;
    s.tickets[0].status = TicketState::DispatchWaiting;
    assert!(card(&s, &s.tickets[0]).status_gear_angle(true, 300).is_none());
}

#[test]
fn errors_and_unanswered_work_stay_in_overview() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let mut state = FlowState::default();
    state.observe("test", &s, true, 100_000);
    s.commands[0].state = CommandState::Failed;
    s.tickets[0].status = TicketState::HandoffBlocked;
    state.observe("test", &s, true, 222_000);
    state.observe("test", &s, true, 999_000);
    assert_eq!(flow_cards(&s, None).count(), 1);
    assert!(card(&s, &s.tickets[0]).failure.is_some());
    complete(&mut s);
    let mut question = crate::tests::fixture().snapshot.unwrap().questions[0].clone();
    question.command_id = s.commands[0].id;
    s.questions.push(question);
    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    state.observe("test", &s, true, 1_000_000);
    assert_eq!(flow_cards(&s, None).count(), 1);
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Execution);
}

#[test]
fn old_archive_stays_hidden_and_only_motion_freezes_offline() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let mut state = FlowState::default();
    complete(&mut s);
    state.observe("test", &s, true, 300_000);
    assert_eq!(flow_cards(&s, None).count(), 0);
    s.commands[0].state = CommandState::Accepted;
    s.tickets[0].status = TicketState::InProgress;
    state.observe("test", &s, true, 301_000);
    complete(&mut s);
    s.tickets[0].state_changed_unix_ms = 302_000;
    state.observe("test", &s, true, 302_000);
    let id = s.tickets[0].id;
    assert_eq!(state.position(id, Stage::Routing, Vec2::ZERO, false), Vec2::ZERO);
    state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false);
    state.observe("test", &s, true, 302_200);
    let position = state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false);
    assert!(position.x > 0.0 && position.x < 100.0);
    state.observe("test", &s, false, 400_000);
    state.observe("test", &s, false, 900_000);
    assert_eq!(state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false), position);
    assert_eq!(flow_cards(&s, None).count(), 0);
    state.motion = false;
    assert_eq!(
        state.position(id, Stage::Result, egui::vec2(400.0, 20.0), false),
        egui::vec2(400.0, 20.0)
    );
}

#[test]
fn cancelled_intents_disappear_from_the_flow_and_remain_in_the_archive() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let state = FlowState::default();
    s.commands.clear();
    s.tickets[0].status = TicketState::Backlog;
    assert_eq!(lanes(&s, &state, None)[0].cards[0].ticket.id, s.tickets[0].id);
    s.tickets[0].draft = true;
    s.tickets[0].status = TicketState::Draft;
    assert!(
        lanes(&s, &state, None).iter().all(|lane| lane.cards.is_empty()),
        "Drafts must stay outside the Overview flow"
    );
    s.tickets[0].draft = false;
    s.tickets[0].status = TicketState::Cancelled;
    assert!(lanes(&s, &state, None).iter().all(|lane| lane.cards.is_empty()));
    assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
    assert_eq!(crate::model::task_status(&s, &s.tickets[0]), crate::tr!("Abgebrochen"));
}

#[test]
fn project_filter_and_runner_stacks_prioritize_waiting_work() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let first = s.tickets[0].project_id;
    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    let second = ProjectId::new();
    for index in 0..7 {
        let mut t = s.tickets[0].clone();
        t.id = TicketId::new();
        t.project_id = if index == 6 { second } else { first };
        t.execution_command = None;
        t.status = TicketState::InProgress;
        t.priority = 3;
        // Share the actual stream, except the task from another project.
        if index != 6 {
            s.streams[0].ticket_ids.push(t.id);
        }
        s.tickets.push(t);
    }
    let state = FlowState::default();
    let global = lanes(&s, &state, None);
    let scoped = lanes(&s, &state, Some(first));
    assert_eq!(global.iter().map(|l| l.cards.len()).sum::<usize>(), 8);
    assert_eq!(scoped.iter().map(|l| l.cards.len()).sum::<usize>(), 7);
    let executing = scoped.iter().find(|l| l.key == "implementation").unwrap();
    assert_eq!(executing.cards.len(), 7);
    assert!(executing.cards[0].waiting);
    assert_eq!(executing.key, "implementation");
    assert_eq!(executing.title, "Implementer");
    let other = lanes(&s, &state, Some(second));
    assert_eq!(other.iter().map(|l| l.cards.len()).sum::<usize>(), 1);
}

fn frame(app: &mut App, size: Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.backend.context().clone();
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    )
}

#[test]
fn overview_phase_change_moves_the_card_and_reflows_both_lanes_together() {
    use factory_protocol::desktop_reads::{ViewQuery, SCROLL_CAPABILITY};
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    let project = app.settings.project;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(SCROLL_CAPABILITY.into());
    snapshot.commands.clear();
    snapshot.questions.clear();
    let moving = &mut snapshot.tickets[0];
    moving.status = TicketState::Backlog;
    moving.execution_command = None;
    let moving_id = moving.id;
    let mut source = moving.clone();
    source.id = TicketId::new();
    source.priority -= 1;
    let source_id = source.id;
    let mut destination = source.clone();
    destination.id = TicketId::new();
    destination.status = TicketState::Validating;
    let destination_id = destination.id;
    snapshot.tickets.extend([source, destination]);
    app.desktop_window = Some((ViewQuery { view: "overview".into(), project,
        navigation_project: project, overview_project: project, ..Default::default() },
        None, None, vec![], None));

    let size = egui::vec2(1800.0, 1000.0);
    let ctx = app.backend.context().clone();
    let card_rect = |id| -> Rect {
        ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap()
    };
    frame(&mut app, size, vec![]);
    let before = [moving_id, source_id, destination_id].map(card_rect);

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Validating;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    assert_eq!([moving_id, source_id, destination_id].map(card_rect).map(|r| r.min), before.map(|r| r.min));

    app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    let halfway = [moving_id, source_id, destination_id].map(card_rect);

    app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    let after = [moving_id, source_id, destination_id].map(card_rect);
    assert_eq!(after[0].left(), before[2].left());
    assert!(after[1].top() < before[1].top());
    assert!(after[2].top() > before[2].top());
    for i in 0..3 {
        assert!(halfway[i].min.distance(before[i].min.lerp(after[i].min, 0.5)) < 0.1);
    }
}

