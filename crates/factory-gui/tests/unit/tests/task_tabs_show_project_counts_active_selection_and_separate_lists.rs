#[test]
fn task_tabs_show_project_counts_active_selection_and_separate_lists() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut draft = snapshot.tickets[0].clone();
    draft.id = TicketId::new();
    draft.title = "Nur im Draft-Tab".into();
    draft.draft = true;
    draft.status = TicketState::Draft;
    draft.execution_command = None;
    snapshot.tickets.push(draft);
    let mut archived = snapshot.tickets[0].clone();
    archived.id = TicketId::new();
    archived.title = "Nur im Archiv-Tab".into();
    archived.status = TicketState::Done;
    let mut success = snapshot.commands[0].clone();
    success.id = CommandId::new();
    success.state = CommandState::Succeeded;
    success.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    archived.execution_command = Some(success.id);
    snapshot.commands.push(success);
    snapshot.tickets.push(archived);
    let mut failure = snapshot.tickets[0].clone();
    failure.id = TicketId::new();
    failure.title = "Fehler bleibt aktuell".into();
    failure.status = TicketState::HandoffBlocked;
    failure.execution_command = None;
    snapshot.tickets.push(failure);
    let mut foreign = snapshot.tickets[0].clone();
    foreign.id = TicketId::new();
    foreign.project_id = ProjectId::new();
    snapshot.tickets.push(foreign);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 900.0), events);
    let tab = |index: usize| {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                "test-task-bucket-tab",
                index,
            )))
        })
        .unwrap()
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    assert_eq!(app.task_filter, TaskBucket::Current.index());
    assert_eq!([tab(0).2, tab(1).2, tab(2).2], [Some(2), Some(1), Some(1)]);
    let controls = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-controls-row")))
        .unwrap();
    assert!((controls.right() - tab(2).0.right()).abs() < 1.0);
    assert!((controls.center().y - tab(0).0.center().y).abs() < 2.0);
    assert!(tab(0).0.right() < tab(1).0.left() && tab(1).0.right() < tab(2).0.left());
    for index in [0, 1, 2] {
        let pos = tab(index).0.center();
        let _ = draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let output = draw(&mut app, vec![]);
        assert!(tab(index).1);
        for other in [0, 1, 2] {
            assert_eq!(tab(other).1, other == index);
        }
        let text = frame_text(&output);
        for expected in ["Queue (2)", "Entwurf (1)", "Archiv (1)"] {
            assert!(text.iter().any(|t| t == expected));
        }
        assert_eq!(text.iter().any(|t| t == "Nur im Draft-Tab"), index == 1);
        assert_eq!(text.iter().any(|t| t == "Nur im Archiv-Tab"), index == 2);
        assert_eq!(
            text.iter().any(|t| t == "Fehler bleibt aktuell"),
            index == 0
        );
        assert!(!text
            .iter()
            .any(|t| t == "Aktiv / wartend" || t == "Erledigt / Fehler" || t == "Alle"));
        let rect = tab(index).0;
        assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::epaint::Shape::Rect(r) if r.fill==crate::app::BLUE && r.rect.left()==rect.left() && (r.rect.bottom()-rect.bottom()).abs()<1.0)),"Active tab must have an accent underline");
    }
    app.query = "Kein Treffer".into();
    let _ = draw(&mut app, vec![]);
    assert_eq!(
        [tab(0).2, tab(1).2, tab(2).2],
        [Some(2), Some(1), Some(1)],
        "Tab counts must not shrink with the search query"
    );
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let completed = snapshot
        .tickets
        .iter()
        .find(|t| t.title == "Nur im Archiv-Tab")
        .unwrap()
        .execution_command
        .unwrap();
    snapshot.questions[0].command_id = completed;
    snapshot.questions[0].state = QuestionState::Pending;
    snapshot
        .tickets
        .iter_mut()
        .find(|t| t.title == "Nur im Archiv-Tab")
        .unwrap()
        .status = TicketState::ImplementationNeedsReply;
    let _ = draw(&mut app, vec![]);
    assert_eq!(
        [tab(0).2, tab(1).2, tab(2).2],
        [Some(3), Some(1), Some(0)],
        "A canonical NeedsReply server event must move the task back to current without a write"
    );
    assert!(
        app.settings.pending.is_empty(),
        "Archiving is a read-only grouping, not a workflow mutation"
    );
}

#[test]
fn task_search_and_tabs_share_one_row_at_small_and_large_sizes() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 {
            shell_frame(&mut app, size, vec![]);
        }
        let search = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-search")))
            .unwrap();
        let first = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                    "test-task-bucket-tab",
                    0_usize,
                )))
            })
            .unwrap()
            .0;
        let last = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                    "test-task-bucket-tab",
                    2_usize,
                )))
            })
            .unwrap()
            .0;
        assert!(
            search.right() < first.left(),
            "{size:?}: {search:?} {first:?}"
        );
        assert!((search.center().y - first.center().y).abs() < 2.0);
        assert!(last.right() <= size.x - 20.0, "{size:?}: {last:?}");
    }
}

#[test]
fn question_archive_contains_only_answered_questions_and_sessions_close_only_on_evidence() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let project = s.projects[0].id;
    s.questions[0].state = QuestionState::Answered;
    for state in [
        QuestionState::Pending,
        QuestionState::Rejected,
        QuestionState::AnswerQueued,
        QuestionState::Unknown,
    ] {
        s.questions[1].state = state;
        let current = question_groups_for_tab(&s, project, false);
        let archived = question_groups_for_tab(&s, project, true);
        assert_eq!(current.values().flatten().count(), 1, "{state:?}");
        assert_eq!(archived.values().flatten().count(), 1);
        assert_eq!(current.values().next().unwrap()[0].state, state);
        assert_eq!(
            archived.values().next().unwrap()[0].state,
            QuestionState::Answered
        );
    }
    let mut command = s.commands[0].clone();
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(
        !session_closed(&s, &command),
        "Finishing a task must not close a reusable session"
    );
    s.runtime_terminations.push(RuntimeTermination {
        automatic_failover: false,
        binding: None,
        request_id: RequestId::new(),
        command_id: command.id,
        stream_id: command.stream_id,
        runner_id: command.runner_id,
        ownership_epoch: command.ownership_epoch,
        runtime: RuntimeRef {
            container_id: "container".into(),
            started_at: "time".into(),
        },
        previous_request: None,
        reason: "Test".into(),
        state: TerminationState::Requested,
        summary: String::new(),
        proof: None,
        result: None,
        archive_may_be_incomplete: false,
    });
    for state in [
        TerminationState::Requested,
        TerminationState::Unknown,
        TerminationState::Stopped,
    ] {
        s.runtime_terminations[0].state = state;
        assert_eq!(
            session_closed(&s, &command),
            state == TerminationState::Stopped
        );
    }
    s.runtime_terminations.clear();
    s.session_closures.push(SessionClosure {
        request_id: RequestId::new(),
        root_command_id: command.session_root(),
        last_command_id: command.id,
        session_id: command.session_id(),
        reason: "Geschlossen".into(),
        closed_unix_ms: 1,
    });
    assert!(session_closed(&s, &command));
}
