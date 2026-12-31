#[test]
fn overview_navigation_requires_a_project_and_sits_below_intents() {
    let mut app = fixture();
    let project = app.settings.project.take();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 900.0), events);

    draw(&mut app, vec![]);
    let row = |page| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", page))))
            .unwrap()
    };
    let overview = row(Page::Overview);
    assert!(row(Page::Sessions).bottom() <= row(Page::Tasks).top());
    assert!(row(Page::Tasks).bottom() <= overview.top());
    assert_hover_tooltip(
        &ctx,
        overview.center(),
        crate::tr!("Wähle zuerst ein Projekt aus."),
        |events| draw(&mut app, events),
    );
    draw(&mut app, click_events(overview.center()));
    assert_ne!(app.page(), Page::Overview);
    app.settings.page = Page::Overview; // A saved destination can be restored before project selection.
    let output = draw(&mut app, vec![]);
    let labels = frame_text(&output);
    assert!(labels
        .iter()
        .any(|label| label == crate::tr!("Projekt auswählen")));
    assert!(app
        .backend
        .desktop_query_is_current(&factory_protocol::desktop_reads::ViewQuery {
            view: "metadata".into(),
            ..Default::default()
        }));

    app.settings.page = Page::Tasks;
    app.settings.project = project;
    draw(&mut app, vec![]);
    draw(&mut app, click_events(row(Page::Overview).center()));
    assert_eq!(app.page(), Page::Overview);
}

#[test]
fn overview_navigation_gear_rotates_only_during_work_and_waiting_clock_stays_quiet() {
    let mut app = fixture();
    // The canonical Intent state, not a stale native progress phase, drives the menu.
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
        TicketState::ImplementationNeedsReply;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, time| {
        let output = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..frame_input(egui::vec2(1360.0, 1000.0), vec![])
            },
            |ctx| app.draw_shell(ctx),
        );
        let row: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-project-navigation", Page::Overview))))
            .unwrap();
        let gear = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(t)
                if t.galley.job.text == egui_phosphor::regular::GEAR_SIX && row.contains(t.pos) =>
            {
                let center = t.pos
                    + egui::emath::Rot2::from_angle(t.angle)
                        * t.galley.mesh_bounds.center().to_vec2();
                assert!((center.x - (row.right() - 26.0)).abs() < 0.1);
                assert!((center.y - row.center().y).abs() < 0.1);
                Some((t.angle, t.fallback_color))
            }
            egui::epaint::Shape::Text(t)
                if t.galley.job.text == egui_phosphor::regular::CLOCK && row.contains(t.pos) =>
            {
                Some((t.angle, t.galley.job.sections[0].format.color))
            }
            _ => None,
        });
        (row, gear)
    };
    let _ = draw(&mut app, 0.0);
    let (idle_row, idle) = draw(&mut app, 0.1);
    assert_eq!(idle, None); // Waiting for answers is not work.
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut other_project = s.projects[0].clone();
    other_project.id = ProjectId::new();
    s.streams[0].project_id = other_project.id;
    s.projects.push(other_project);
    s.questions.clear();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].status = TicketState::InProgress;

    let (working_row, first_angle) = draw(&mut app, 0.2);
    let (_, second_angle) = draw(&mut app, 0.4);
    assert_eq!(working_row, idle_row);
    assert!(second_angle.unwrap().0 > first_angle.unwrap().0);
    assert_eq!(first_angle.unwrap().1, crate::app::BLUE);
    assert_eq!(second_angle.unwrap().1, crate::app::BLUE);
    app.factory_flow.motion = false;
    assert_eq!(draw(&mut app, 0.6).1, Some((0.0, crate::app::BLUE)));
    app.factory_flow.motion = true;
    app.online = false;
    assert_eq!(draw(&mut app, 0.8).1, None);
    app.online = true;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Pending;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
        TicketState::ImplementationQueued;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].state_changed_unix_ms =
        crate::overview::now_ms();
    assert_eq!(draw(&mut app, 0.9).1.unwrap().1, crate::app::BLUE);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].state_changed_unix_ms = 1;
    let (waiting_row, waiting) = draw(&mut app, 1.0);
    let (_, waiting_later) = draw(&mut app, 1.1);
    assert_eq!(waiting_row, idle_row);
    assert_eq!(waiting.unwrap().1, crate::app::AMBER);
    assert_eq!(waiting_later.unwrap().1, crate::app::AMBER);
    assert_eq!(waiting.unwrap().0, 0.0);
    assert_eq!(waiting_later.unwrap().0, 0.0);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
        TicketState::TargetMainConfirmed;
    assert_eq!(draw(&mut app, 1.2).1, None);
}

#[test]
fn overview_navigation_distinguishes_questions_from_waiting_and_blocked_intents() {
    use crate::app::{AMBER, PURPLE, RED};
    use egui_phosphor::regular::{CLOCK, GEAR_SIX, QUESTION, WARNING_CIRCLE};

    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
        TicketState::ImplementationNeedsReply;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 1000.0), events);
    let overview_row = || -> egui::Rect {
        ctx.data(|d| d.get_temp(egui::Id::new(("test-project-navigation", Page::Overview))))
            .unwrap()
    };
    let status_icons = |output: egui::FullOutput| {
        let row = overview_row();
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text)
                    if matches!(
                        text.galley.job.text.as_str(),
                        GEAR_SIX | CLOCK | QUESTION | WARNING_CIRCLE
                    ) && row.contains(text.pos) =>
                {
                    let color = if text.galley.job.text == GEAR_SIX {
                        text.fallback_color
                    } else {
                        text.galley.job.sections[0].format.color
                    };
                    Some((text.galley.job.text.clone(), color))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(
        status_icons(draw(&mut app, vec![])),
        [(QUESTION.to_owned(), PURPLE)]
    );

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut other = s.tickets[0].clone();
    other.id = TicketId::new();
    other.execution_command = None;
    other.status = TicketState::Backlog;
    s.tickets.push(other);
    assert_eq!(
        status_icons(draw(&mut app, vec![])),
        [(QUESTION.to_owned(), PURPLE)]
    );

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::HandoffBlocked;
    assert_eq!(
        status_icons(draw(&mut app, vec![])),
        [(WARNING_CIRCLE.to_owned(), RED)]
    );

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets.pop();
    for question in &mut s.questions {
        question.state = QuestionState::Answered;
    }
    s.tickets[0].status = TicketState::ImplementationQueued;
    s.commands[0].state = CommandState::Pending;
    assert_eq!(
        status_icons(draw(&mut app, vec![])),
        [(CLOCK.to_owned(), AMBER)]
    );

    // A finished proposal still awaits the user's explicit decision.
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    let spec = s.commands[0].agent_spec.as_mut().unwrap();
    spec.discussion = true;
    spec.read_only = true;
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    app.settings.page = Page::Overview;
    let output = draw(&mut app, vec![]);
    let labels = frame_text(&output);
    assert!(!labels
        .iter()
        .any(|label| label == crate::tr!("Diskussion: Umsetzung einreihen")));
    assert!(labels
        .iter()
        .any(|label| label
            == crate::model::intent_status_label(TicketState::DiscussionNeedsDecision)));
    assert_eq!(status_icons(output), [(QUESTION.to_owned(), PURPLE)]);
    let row = overview_row();
    assert_hover_tooltip(
        &ctx,
        egui::pos2(row.right() - 26.0, row.center().y),
        crate::tr!("Antwort oder Entscheidung erforderlich"),
        |events| draw(&mut app, events),
    );

    // Another queued intent must not turn a visible request for a reply into a gear.
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut queued = s.tickets[0].clone();
    queued.id = TicketId::new();
    queued.execution_command = None;
    queued.status = TicketState::Backlog;
    queued.routing_note.clear();
    s.tickets.push(queued);
    assert_eq!(
        status_icons(draw(&mut app, vec![])),
        [(QUESTION.to_owned(), PURPLE)]
    );

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::HandoffBlocked;
    assert_eq!(
        status_icons(draw(&mut app, vec![])),
        [(WARNING_CIRCLE.to_owned(), RED)]
    );

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets.pop();
    let command = &mut s.commands[0];
    command.state = CommandState::Pending;
    command.agent_progress = None;
    s.tickets[0].status = TicketState::DiscussionQueued;
    assert_eq!(
        status_icons(draw(&mut app, vec![])),
        [(CLOCK.to_owned(), AMBER)]
    );
}

#[test]
fn indexed_navigation_totals_do_not_depend_on_the_visible_page_or_search() {
    use crate::app::{BLUE, MUTED};
    use factory_protocol::desktop_reads::DirectsAttention;
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities
            .push(factory_protocol::desktop_reads::CAPABILITY.into());
        let project = app.settings.project.unwrap();
        app.navigation_counts = Some(factory_protocol::desktop_reads::NavigationCounts {
            sync_revision: None,
            overview_attention: Some(factory_protocol::desktop_reads::OverviewAttention::Blocked),
            overview_waiting_acceptance: false,
            overview_wait_yellow_at_ms: None,
            project_id: project,
            intents: 123,
            drafts: 4,
            sync_attention: true,
            working_sessions: 9,
            activity_working: 2,
            activity_open: 1,
            working_agents: Some(5),
            directs_attention: Some(DirectsAttention::NeedsInput),
            directs_open: Some(42),
        });
        let ctx = app.backend.context().clone();
        for (page, search) in [
            (Page::Overview, ""),
            (Page::Tasks, "unmatched"),
            (Page::Sessions, ""),
            (Page::ProjectActivity, ""),
        ] {
            app.set_page(page);
            app.query = search.into();
            let attention = match page {
                Page::Overview => DirectsAttention::Idle,
                Page::Tasks => DirectsAttention::WorkingNeedsInput,
                Page::Sessions => DirectsAttention::Working,
                _ => DirectsAttention::NeedsInput,
            };
            let working = matches!(
                attention,
                DirectsAttention::Working | DirectsAttention::WorkingNeedsInput
            );
            let needs_input = matches!(
                attention,
                DirectsAttention::NeedsInput | DirectsAttention::WorkingNeedsInput
            );
            app.navigation_counts.as_mut().unwrap().directs_attention = Some(attention);
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            // Deliberately unrelated list pages, including an empty search.
            if page != Page::Overview {
                s.tickets.clear();
                s.commands.clear();
                s.questions.clear();
            }
            let draw = |app: &mut App, time| {
                ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        ..frame_input(size, vec![])
                    },
                    |ctx| app.draw_shell(ctx),
                )
            };
            for _ in 0..2 {
                let _ = draw(&mut app, 0.7);
            }
            let output = draw(&mut app, 0.7);
            let badges = |page| {
                ctx.data(|d| {
                    d.get_temp::<Vec<(usize, egui::Color32)>>(egui::Id::new((
                        "test-project-navigation-badges",
                        page,
                    )))
                })
                .unwrap()
            };
            assert_eq!(badges(Page::Tasks), vec![(4, MUTED)]);
            assert_eq!(
                badges(Page::Sessions),
                if attention == DirectsAttention::Idle {
                    vec![(42, MUTED)]
                } else {
                    vec![]
                }
            );
            let (row, plus) = ctx.data(|d| {
                (
                    d.get_temp::<egui::Rect>(egui::Id::new((
                        "test-project-navigation",
                        Page::Sessions,
                    )))
                    .unwrap(),
                    d.get_temp::<egui::Rect>(egui::Id::new((
                        "test-navigation-action",
                        crate::tr!("+ Chat"),
                    )))
                    .unwrap(),
                )
            });
            let glyph = if attention == DirectsAttention::NeedsInput {
                egui_phosphor::regular::CHAT_CIRCLE_TEXT
            } else {
                egui_phosphor::regular::GEAR_SIX
            };
            let color = if needs_input {
                crate::app::PURPLE
            } else {
                BLUE
            };
            let indicator_angle = |output: &egui::FullOutput| {
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text == glyph
                            && row.contains_rect(text.visual_bounding_rect())
                            && text.visual_bounding_rect().right() < plus.left() =>
                    {
                        Some(text.angle)
                    }
                    _ => None,
                })
            };
            assert_eq!(
                indicator_angle(&output).is_some(),
                attention != DirectsAttention::Idle
            );
            if attention == DirectsAttention::Idle {
                assert!(output.shapes.iter().any(
                    |shape| matches!(&shape.shape, egui::Shape::Text(text)
                    if text.galley.job.text == "42"
                        && row.contains_rect(text.visual_bounding_rect())
                        && text.visual_bounding_rect().right() < plus.left())
                ));
            }
            if attention != DirectsAttention::Idle {
                assert!(output.shapes.iter().any(
                    |shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == glyph && (text.angle != 0.0) == working
                    && text.galley.job.sections.iter().all(|section| section.format.color == color)
                    && row.contains_rect(text.visual_bounding_rect())
                    && text.visual_bounding_rect().right() < plus.left())
                ));
            }
            if working {
                let later = draw(&mut app, 0.9);
                assert_ne!(
                    indicator_angle(&output),
                    indicator_angle(&later),
                    "Working chat navigation gears must rotate between frames"
                );
            }
            assert_eq!(badges(Page::ProjectActivity), vec![(5, BLUE)]);
            let agents_row = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new((
                        "test-project-navigation",
                        Page::ProjectActivity,
                    )))
                })
                .unwrap();
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text() == "5" && agents_row.contains_rect(text.visual_bounding_rect()))),
                "The working-agent total must actually be painted in the Agents menu row");
            assert_eq!(
                ctx.data(|d| d.get_temp::<Option<crate::overview::FactoryAttention>>(
                    egui::Id::new("test-overview-navigation-attention")
                ))
                .flatten(),
                Some(crate::overview::FactoryAttention::Blocked),
                "The Overview warning must survive unrelated and empty pages"
            );
            if page == Page::Overview {
                assert!(app.backend.desktop_query_is_current(
                    &factory_protocol::desktop_reads::ViewQuery {
                        view: "overview".into(),
                        project: Some(project),
                        navigation_project: Some(project),
                        overview_project: Some(project),
                        ..Default::default()
                    }
                ));
            }
        }
    }
}

#[test]
fn overview_attention_uses_the_requested_project_even_on_an_empty_indexed_page() {
    use crate::overview::FactoryAttention;
    use factory_protocol::desktop_reads::{OverviewAttention, ProjectPickerEntry};
    let mut app = fixture();
    let current = app.settings.project.unwrap();
    let other = ProjectId::new();
    let empty = ProjectId::new();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets.clear();
    snapshot
        .server_capabilities
        .push(factory_protocol::desktop_reads::CAPABILITY.into());
    app.project_picker = [
        (
            current,
            ProjectPickerEntry {
                overview_attention: Some(OverviewAttention::Working),
                ..Default::default()
            },
        ),
        (
            other,
            ProjectPickerEntry {
                overview_attention: Some(OverviewAttention::Questions),
                overview_waiting_acceptance: true,
                has_logo: true,
                ..Default::default()
            },
        ),
        (empty, ProjectPickerEntry::default()),
    ]
    .into();
    assert_eq!(
        app.project_overview_attention(app.snapshot.as_deref(), current),
        Some(FactoryAttention::Working)
    );
    assert_eq!(
        app.project_overview_attention(app.snapshot.as_deref(), other),
        Some(FactoryAttention::WaitingAcceptance)
    );
    assert_eq!(
        app.project_overview_attention(app.snapshot.as_deref(), empty),
        None
    );
    app.online = false;
    assert_eq!(
        app.project_overview_attention(app.snapshot.as_deref(), other),
        None
    );
}
