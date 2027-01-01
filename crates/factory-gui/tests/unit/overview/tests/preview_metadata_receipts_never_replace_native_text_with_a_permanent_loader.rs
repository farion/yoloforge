use super::*;
use crate::{
    app::{AMBER, RED},
    model::{task_bucket, Page, TaskBucket},
};
use std::sync::Arc;

#[test]
fn preview_metadata_receipts_never_replace_native_text_with_a_permanent_loader() {
    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_snapshot_mut();
    let root = snapshot.commands[0].id;
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.state = QuestionState::Unknown;
    question.external.payload = serde_json::json!({"_factory_metadata_only":true});
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: serde_json::json!({"id":"msg_final","type":"assistant",
            "content":[{"type":"text","text":"Erste Zeile\n\nZweite Zeile\n\nAbschlussantwort"}]}),
    };
    let before = app.tabs.len();
    let lines =
        crate::conversation::preview_lines(&mut app, root, vec![(root, Arc::new(entry))], 3);
    assert_eq!(
        lines
            .iter()
            .map(|line| line.job.text.as_str())
            .collect::<Vec<_>>(),
        ["Erste Zeile", "Zweite Zeile", "Abschlussantwort"]
    );
    assert_eq!(
        app.tabs.len(),
        before,
        "A passive preview must not open a question tab"
    );
    assert!(
        app.tabs
            .iter()
            .all(|tab| tab.question_details_loading.is_empty()),
        "Overview rendering must not start question detail requests"
    );
}

#[test]
fn finished_realtime_motion_does_not_keep_repainting_after_an_offline_pause() {
    let mut flow = FlowState::default();
    flow.clock = 100;
    flow.dismissal_clock = 10_000;
    flow.positions.insert(
        TicketId::new(),
        Motion {
            stage: Stage::Result,
            from: Vec2::ZERO,
            to: Vec2::splat(10.0),
            since: 9_000,
            realtime: true,
        },
    );
    assert!(
        !flow.moving(),
        "settled user-action motion uses the non-paused clock"
    );
    flow.dismissal_clock = 9_001;
    assert!(flow.moving(), "an unfinished dismissal must still animate");
    flow.positions.values_mut().next().unwrap().realtime = false;
    flow.positions.values_mut().next().unwrap().since = 0;
    assert!(
        flow.moving(),
        "normal transitions use the paused workflow clock"
    );
    flow.clock = 10_000;
    assert!(!flow.moving());
}

#[test]
fn resting_overview_cards_do_not_request_continuous_animation_frames() {
    for count in [0, 1, 25] {
        let mut app = crate::tests::fixture();
        let snapshot = app.fixture_snapshot_mut();
        snapshot.server_capabilities.clear();
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        let mut ticket = snapshot.tickets[0].clone();
        ticket.status = TicketState::TargetMainConfirmed;
        snapshot.tickets = (0..count)
            .map(|index| {
                let mut ticket = ticket.clone();
                ticket.id = TicketId::new();
                ticket.key = format!("IDLE-{index}");
                ticket
            })
            .collect();
        let ctx = app.backend.context().clone();
        let mut delay = Duration::ZERO;
        for frame in 0..8 {
            if let Some(snapshot) = &app.snapshot {
                app.factory_flow
                    .observe(&app.server, snapshot, true, frame * 1_000);
            }
            let output = ctx.run(
                egui::RawInput {
                    time: Some(frame as f64),
                    ..crate::tests::frame_input(egui::vec2(1440.0, 1232.0), vec![])
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
                },
            );
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert!(
            delay >= Duration::from_millis(200),
            "{count} resting cards must not create an animation loop: {delay:?}, {:?}",
            ctx.repaint_causes()
        );
    }
}

#[test]
fn working_overview_still_requests_animation_frames() {
    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_snapshot_mut();
    snapshot.server_capabilities.clear();
    snapshot.questions.clear();
    snapshot.tickets[0].status = TicketState::InProgress;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let ctx = app.backend.context().clone();
    for frame in 0..8 {
        app.factory_flow.observe(
            &app.server,
            app.snapshot.as_deref().unwrap(),
            true,
            frame * 1_000,
        );
        let output = ctx.run(
            egui::RawInput {
                time: Some(frame as f64),
                ..crate::tests::frame_input(egui::vec2(1440.0, 1232.0), vec![])
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
            },
        );
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                <= Duration::from_millis(33)
        );
    }
}

#[test]
fn durable_runner_name_survives_absence_from_presence_without_fabricating_a_connection() {
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    let runner = snapshot.commands[0].runner_id;
    snapshot.runner_names.insert(runner, "Windows".into());
    snapshot.runners.clear();
    let mut ticket = snapshot.tickets[0].clone();
    ticket.status = TicketState::InProgress;
    ticket.execution_command = Some(snapshot.commands[0].id);
    assert_eq!(card_actor(&snapshot, &card(&snapshot, &ticket)), "Windows");
    assert!(
        snapshot.runners.is_empty(),
        "A durable name is not an online Runner"
    );
}

#[test]
fn fixed_runner_is_shown_during_orchestration_without_overriding_actual_execution() {
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    let mut selected = snapshot.runners[0].clone();
    selected.id = RunnerId::new();
    selected.name = "Selected Runner".into();
    let runner = selected.id;
    snapshot.runners.push(selected);
    let mut ticket = snapshot.tickets[0].clone();
    ticket.requested_runner = Some(runner);
    for status in [
        TicketState::Backlog,
        TicketState::Dispatching,
        TicketState::WaitingRunner,
    ] {
        ticket.status = status;
        assert_eq!(
            card_actor(&snapshot, &card(&snapshot, &ticket)),
            "Selected Runner"
        );
    }
    // Once work is assigned, show the real execution rather than hiding a
    // discrepancy behind the requested assignment.
    ticket.status = TicketState::InProgress;
    ticket.execution_command = Some(snapshot.commands[0].id);
    let actual = snapshot
        .runners
        .iter()
        .find(|r| r.id == snapshot.commands[0].runner_id)
        .unwrap();
    assert_eq!(
        card_actor(&snapshot, &card(&snapshot, &ticket)),
        actual.name
    );
    ticket.status = TicketState::Dispatching;
    snapshot.runners.retain(|r| r.id != runner);
    assert_eq!(
        card_actor(&snapshot, &card(&snapshot, &ticket)),
        crate::tr!("Unbekannter Runner")
    );
}

#[test]
fn validation_notice_uses_the_factory_script_not_the_legacy_test_command() {
    let (mut app, project) = crate::tests::project_fixture();
    app.fixture_snapshot_mut().projects[0]
        .profile
        .test_command
        .clear();
    assert!(
        !missing_validation(&app, project),
        "No warning before the Factory inspected the script"
    );
    app.project_picker
        .entry(project)
        .or_default()
        .validation_script = Some(true);
    assert!(
        !missing_validation(&app, project),
        "An existing validate.sh needs no legacy test command"
    );
    app.project_picker
        .get_mut(&project)
        .unwrap()
        .validation_script = Some(false);
    assert!(missing_validation(&app, project));
    app.fixture_snapshot_mut().projects[0].profile.test_command = "cargo test".into();
    assert!(
        missing_validation(&app, project),
        "A legacy test command does not create validate.sh"
    );
    assert!(!missing_validation(&app, ProjectId::new()));
}

#[test]
fn validation_notice_is_orange_and_wraps_inside_a_narrow_area() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let output = ctx.run(
        crate::tests::frame_input(egui::vec2(320.0, 240.0), vec![]),
        |ctx| {
            egui::CentralPanel::default().show(ctx, validation_notice);
        },
    );
    let text = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("Kein Validate-Script") => {
                Some(text)
            }
            _ => None,
        })
        .unwrap();
    assert!(text.pos.x + text.galley.size().x <= 320.0);
    assert!(text
        .galley
        .job
        .sections
        .iter()
        .all(|section| section.format.color == AMBER));
    let link = ctx
        .data_mut(|data| data.get_temp::<Rect>(egui::Id::new("test-validation-chat-link")))
        .unwrap();
    assert!(link.right() <= 320.0);
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(rect) if rect.fill == AMBER.gamma_multiply(0.12)
            && rect.rect.contains_rect(link))));
}

#[test]
fn validation_notice_chat_link_is_clickable() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let render = |events| {
        let mut clicked = false;
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(640.0, 240.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    clicked |= validation_notice(ui);
                });
            },
        );
        clicked
    };
    for _ in 0..3 {
        assert!(!render(vec![]));
    }
    let link = ctx
        .data_mut(|data| data.get_temp::<Rect>(egui::Id::new("test-validation-chat-link")))
        .unwrap();
    assert!(render(crate::tests::click_events(link.center())));
}

#[test]
fn intent_milestone_states_follow_the_current_workflow() {
    use TicketState::*;
    for (state, completed, working) in [
        (Draft, 0, false),
        (Backlog, 1, false),
        (InProgress, 1, true),
        (ValidationQueued, 2, false),
        (Validating, 2, true),
        (ReworkQueued, 1, false),
        (IntegrationQueued, 3, false),
        (TargetMainPending, 3, true),
        (TargetMainConfirmed, 4, false),
        (WaitingAcceptance, 4, false),
        (Accepted, 5, false),
    ] {
        assert_eq!(state.completed_milestones(), completed, "{state:?}");
        assert_eq!(state.milestone_working(), working, "{state:?}");
    }
}

#[test]
fn intent_milestones_are_bottom_right_and_only_active_icon_fades() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    snapshot.tickets[0].status = TicketState::Validating;
    let card = card(&snapshot, &snapshot.tickets[0]);
    let icons = [
        icons::CLOCK,
        icons::GEAR_SIX,
        icons::SHIELD_CHECK,
        icons::PLUGS_CONNECTED,
        icons::CHECK_CIRCLE,
    ];
    for preview in [false, true] {
        let render = |time| {
            let mut bounds = Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let width = design::FLOW_MIN_CARD_WIDTH;
                        let height = card_height(ui, &snapshot, &card, width)
                            + if preview { activity_height(ui) } else { 0.0 };
                        bounds = Rect::from_min_size(ui.cursor().min, egui::vec2(width, height));
                        draw_card(
                            ui,
                            &snapshot,
                            &card,
                            &[],
                            bounds,
                            width,
                            preview.then_some(("Reviewer", &[][..])),
                            None,
                            true,
                            0,
                        );
                    });
                },
            );
            let expected =
                design::IntentMilestones::rect(bounds.right() - CARD_INSET, bounds.bottom() - 16.0);
            let mut found = Vec::new();
            for entry in output.shapes {
                if let egui::Shape::Text(text) = entry.shape {
                    let center = text.visual_bounding_rect().center();
                    if expected.expand(1.0).contains(center)
                        && icons.contains(&text.galley.job.text.as_str())
                    {
                        found.push((
                            text.galley.job.text.clone(),
                            text.pos.x,
                            text.fallback_color,
                        ));
                    }
                }
            }
            assert!(found.windows(2).all(|pair| pair[0].1 < pair[1].1));
            assert_eq!(
                found
                    .iter()
                    .map(|(icon, _, _)| icon.as_str())
                    .collect::<Vec<_>>(),
                icons
            );
            found
                .into_iter()
                .map(|(_, _, color)| color)
                .collect::<Vec<_>>()
        };
        let start = if preview { 1.6 } else { 0.0 };
        let bright = render(start);
        let faded = render(start + 0.8);
        assert_eq!(
            bright,
            [
                GREEN,
                GREEN,
                BLUE,
                Color32::from_gray(128),
                Color32::from_gray(128)
            ]
        );
        assert_eq!(
            faded,
            [
                bright[0],
                bright[1],
                BLUE.gamma_multiply(0.35),
                bright[3],
                bright[4]
            ]
        );
    }
}

#[test]
fn yolo_151_animated_card_keeps_its_wrapped_title_at_the_width_boundary() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let title = "W".repeat(24);
    snapshot.tickets[0].title = title.clone();
    let card = card(&snapshot, &snapshot.tickets[0]);
    let mut boundary = 0.0;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let unwrapped = card_title(ui, "", &title, f32::INFINITY);
            let edge = unwrapped.rows[0].glyphs.last().unwrap().max_x();
            boundary = (edge - 0.5).ceil() - 0.5 + 2.0 * CARD_INSET;
        });
    });
    // Card movement is applied by the lane layout, not draw_card's clock
    // (which only animates status icons). Exercise that actual translation.
    let motion = Motion {
        stage: Stage::Execution,
        from: egui::vec2(950.1, 100.0),
        to: egui::vec2(951.4, 100.0),
        since: 0,
        realtime: false,
    };
    let render = |width, clock| {
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(1600.0, 900.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(
                        motion.at(clock).to_pos2(),
                        egui::vec2(width, card_height(ui, &snapshot, &card, width)),
                    );
                    draw_card(
                        ui,
                        &snapshot,
                        &card,
                        &[],
                        rect,
                        width,
                        None,
                        None,
                        true,
                        clock,
                    );
                });
            },
        );
        output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                egui::Shape::Text(text) if text.galley.job.text == title => Some((
                    text.pos.x,
                    text.galley
                        .rows
                        .iter()
                        .map(|row| row.text())
                        .collect::<Vec<_>>(),
                )),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(render(boundary - 1.0, 0).1.len(), 2);
    assert_eq!(render(boundary + 1.0, 0).1.len(), 1);
    let (initial, expected) = render(boundary, 0);
    let mut moved = false;
    for clock in (100..2800).step_by(100) {
        let (x, rows) = render(boundary, clock);
        moved |= x != initial;
        assert_eq!(rows, expected, "title changed at animation time {clock}");
    }
    assert!(moved);
}

#[test]
fn task_tile_uses_the_ticket_reference_without_repeating_the_project_name() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    snapshot.projects[0].name = "Project name only in tooltip".into();
    snapshot.tickets[0].key = "WOAI-7".into();
    let profile = &mut snapshot.commands[0].agent_spec.as_mut().unwrap().profile;
    profile.model_id = "gpt-5".into();
    profile.provider_id = "factory-openai-test".into();
    let accesses = [ModelAccess {
        details: Default::default(),
        id: profile.provider_id.clone(),
        name: "OpenAI Sub".into(),
        models: vec![profile.model_id.clone()],
        transports: Default::default(),
    }];
    assert_eq!(card_model_label(profile, &[]).as_deref(), Some("gpt-5"));
    let ticket = &snapshot.tickets[0];
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let rect = Rect::from_min_size(ui.cursor().min, design::FLOW_CARD_SIZE);
            draw_card(
                ui,
                &snapshot,
                &card(&snapshot, ticket),
                &accesses,
                rect,
                design::FLOW_CARD_SIZE.x,
                None,
                None,
                false,
                0,
            );
        });
    });
    let text = crate::tests::frame_text(&output);
    let status = card(&snapshot, ticket).status(&snapshot);
    assert!(text.contains(&design::flow_status_text(&status).to_owned()));
    assert!(text.contains(&format!("WOAI-7: {}", task_intent_text(ticket))));
    assert!(text
        .iter()
        .any(|value| value.contains("gpt-5 / OpenAI Sub")));
    assert!(!text.iter().any(|value| value.contains("factory-openai")));
    assert!(!text
        .iter()
        .any(|value| value.contains("Project name only in tooltip")));
}

#[test]
fn card_pill_combines_reference_and_status_with_optional_icon_and_ellipsis() {
    use crate::i18n::{set_language, Language};
    use egui::emath::GuiRounding as _;

    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    for (language, working) in [
        (Language::German, "Bearbeitung"),
        (Language::English, "Working"),
    ] {
        set_language(language);
        let long_reference = "W".repeat(60);
        let draft = crate::tr!("Entwurf");
        for (reference, status, expected, color, elided) in [
            (
                "YOLO-1234",
                crate::tr!("In Bearbeitung"),
                format!("YOLO-1234: {working}"),
                BLUE,
                false,
            ),
            (
                long_reference.as_str(),
                crate::tr!("In Bearbeitung"),
                format!("{long_reference}: {working}"),
                BLUE,
                true,
            ),
            (
                "YOLO-269",
                crate::tr!("Abgeschlossen"),
                format!("YOLO-269: {}", crate::tr!("Abgeschlossen")),
                GREEN,
                false,
            ),
            ("", draft, draft.to_owned(), MUTED, false),
        ] {
            let width = design::FLOW_MIN_CARD_WIDTH - 2.0 * CARD_INSET;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    design::IntentCardPill::status(ui, reference, status, color, Some(0.3), width)
                        .paint(ui, ui.cursor().min);
                });
            });
            let pills: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.rect.height() == design::FLOW_PILL_HEIGHT => {
                        Some(rect)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(pills.len(), 1);
            assert_eq!(pills[0].fill, design::pill_fill(color));
            let pill = pills[0].rect;
            let find_text = |label: &str| {
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                    _ => None,
                })
            };
            let text = find_text(&expected).unwrap();
            assert_eq!(text.galley.elided, elided);
            assert_eq!(text.galley.rows.len(), 1);
            let text_ink = text.visual_bounding_rect();
            assert!(pill.width() <= width && pill.contains_rect(text_ink));
            let center_y = pill.round_to_pixels(output.pixels_per_point).center().y;
            assert!(
                (text_ink.center().y - center_y).abs() * output.pixels_per_point <= 0.51,
                "{expected} must be visually centered: {text_ink:?} in {pill:?}"
            );
            if elided {
                assert_eq!(text.galley.rows[0].glyphs.last().unwrap().chr, '…');
            }
            if color != MUTED {
                let icon_ink = find_text(design::status_icon(color))
                    .unwrap()
                    .visual_bounding_rect();
                assert!(pill.contains_rect(icon_ink));
                assert!(icon_ink.right() <= text_ink.left());
                assert!(
                    (icon_ink.center().y - text_ink.center().y).abs() < 0.1,
                    "icon and label must share a visual center: {icon_ink:?} and {text_ink:?}"
                );
            } else {
                assert!(find_text(design::status_icon(color)).is_none());
            }
        }
    }
    set_language(Language::German);
}

#[test]
fn overview_places_the_complete_wrapped_title_above_the_pill_and_status() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    for width in [design::FLOW_MIN_CARD_WIDTH, 360.0] {
        for rows in 1..=4 {
            let ticket = &mut snapshot.tickets[0];
            ticket.intent_title =
                Some(["First line", "Second line", "Third line", "Fourth line"][..rows].join("\n"));
            ticket.key = "YOLO-1234".into();
            let card = card(&snapshot, &snapshot.tickets[0]);
            let title = format!("YOLO-1234: {}", task_intent_text(card.ticket));
            let mut tile = Rect::NOTHING;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    tile = Rect::from_min_size(
                        ui.cursor().min,
                        egui::vec2(width, card_height(ui, &snapshot, &card, width)),
                    );
                    draw_card(ui, &snapshot, &card, &[], tile, width, None, None, false, 0);
                });
            });
            let pill = output
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Rect(r)
                        if r.rect.height() == design::FLOW_PILL_HEIGHT
                            && tile.contains_rect(r.rect) =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .unwrap();
            let prompt = output
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Text(text) if text.galley.job.text == title => Some(text),
                    _ => None,
                })
                .unwrap();
            assert!(prompt.galley.rows.len() >= rows);
            assert!(!prompt.galley.elided);
            let detail = output
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Text(text) if text.galley.job.text == card.explanation => {
                        Some(text)
                    }
                    _ => None,
                })
                .unwrap();
            assert!(!detail.galley.elided);
            assert_eq!(detail.pos, pill.left_bottom() + egui::vec2(0.0, 4.0));
            assert!(prompt.pos.y + prompt.galley.size().y < pill.top());
            assert!(prompt.pos.y + prompt.galley.size().y <= tile.bottom() - 23.0);
            assert!(detail.pos.y + detail.galley.size().y <= tile.bottom() - 23.0);
        }
    }
}

#[test]
fn task_tile_uses_the_assigned_stream_runner_without_an_active_command() {
    let mut snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let ticket = snapshot.tickets[0].id;
    snapshot.commands.clear();
    let tile = card(
        &snapshot,
        snapshot
            .tickets
            .iter()
            .find(|task| task.id == ticket)
            .unwrap(),
    );
    assert!(tile.command.is_none());
    assert_eq!(card_actor(&snapshot, &tile), "Test-Runner");
}
