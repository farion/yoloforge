#[test]
fn canonical_contract_controls_every_label_lane_and_archive() {
    use crate::i18n::{set_language, Language};
    for language in [Language::German, Language::English] {
        set_language(language);
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        set_language(language);
        for &status in TicketState::ALL {
            s.tickets[0].status = status;
            s.tickets[0].state_changed_unix_ms = 1_000_000;
            // Deliberately conflicting legacy fields and stale command results
            // must never change the canonical contract.
            for note in [
                "",
                factory_protocol::DISCUSSION_OPEN_NOTE,
                INTEGRATION_CONFIRMED_NOTE,
                INTEGRATION_WAITING_NOTE,
                "Orchestrator entscheidet über die Session",
                "Question?",
            ] {
                s.tickets[0].routing_note = note.into();
                s.tickets[0].draft = status != TicketState::Draft;
                for command_state in [
                    CommandState::Pending,
                    CommandState::Accepted,
                    CommandState::Succeeded,
                    CommandState::Failed,
                ] {
                    s.commands[0].state = command_state;
                    let label = if language == Language::German {
                        status.label_de()
                    } else {
                        status.label_en()
                    };
                    let tile = card(&s, &s.tickets[0]);
                    assert_eq!(tile.status(&s), label, "{}", status.code());
                    assert_eq!(intent_status_label(&s, &s.tickets[0]), label);
                    let tone_color = match status.pill_status() {
                        "inactive" => MUTED,
                        "working" => BLUE,
                        "user" => crate::app::PURPLE,
                        "error" => RED,
                        "ready" => GREEN,
                        "technical" if status.wait_yellow_after_ms().is_none() => BLUE,
                        "technical" => AMBER,
                        tone => panic!("Unknown canonical tone {tone}"),
                    };
                    assert_eq!(tile.color(&s), tone_color, "{} {language:?}", status.code());
                    assert_eq!(crate::views::intent_pill_color(status), tone_color);
                    let waiting = status.requires_attention()
                        && (status.permits("answer") || status.permits("implement"));
                    assert_eq!(tile.waiting, waiting);
                    assert_eq!(
                        tile.failure.is_some(),
                        !waiting
                            && status.requires_attention()
                            && matches!(status.tone(), "warning" | "error")
                    );
                    assert_eq!(
                        task_bucket(&s, &s.tickets[0]),
                        if status.permits("accept") {
                            TaskBucket::Current
                        } else if status.completed() || status == TicketState::Cancelled {
                            TaskBucket::Archive
                        } else if status == TicketState::Draft {
                            TaskBucket::Draft
                        } else {
                            TaskBucket::Current
                        }
                    );
                    let flow = FlowState::default();
                    let columns = lanes(&s, &flow, None);
                    let expected = match status.overview() {
                        IntentOverviewColumn::Orchestrator => Some(Stage::Routing),
                        IntentOverviewColumn::Implementer => Some(Stage::Execution),
                        IntentOverviewColumn::Validation => Some(Stage::Validation),
                        IntentOverviewColumn::Completed if status.permits("accept") => {
                            Some(Stage::Result)
                        }
                        IntentOverviewColumn::Completed | IntentOverviewColumn::Hidden => None,
                    };
                    for column in columns {
                        assert_eq!(
                            column.cards.len(),
                            usize::from(expected == Some(column.stage)),
                            "{} / {:?}",
                            status.code(),
                            column.stage
                        );
                    }
                }
            }
        }
    }
    set_language(Language::German);
}

#[test]
fn canonical_state_cards_fit_small_and_large_windows_in_both_languages() {
    use crate::i18n::{set_language, Language};
    for language in [Language::German, Language::English] {
        set_language(language);
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
            let app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            let mut s = (*app.snapshot.unwrap()).clone();
            set_language(language);
            for &status in TicketState::ALL {
                s.tickets[0].status = status;
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let tile = card(&s, &s.tickets[0]);
                            let rect = Rect::from_min_size(
                                ui.cursor().min,
                                egui::vec2(360.0, card_height(ui, &s, &tile, 360.0)),
                            );
                            assert!(screen.contains_rect(rect));
                            draw_card(ui, &s, &tile, &[], rect, rect.width(), None, None, false, 0);
                        });
                    },
                );
                let ticket = &s.tickets[0];
                let explanation = intent_status_description(&s, ticket);
                assert!(!explanation.is_empty());
                assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
                    egui::Shape::Text(text) if text.galley.job.text == explanation && !text.galley.elided
                )), "Missing explanation for {}",status.code());
                let status_label = design::flow_status_text(task_display_status(&s, ticket));
                let expected = if ticket.key.is_empty() {
                    status_label.to_owned()
                } else {
                    format!("{}: {status_label}", ticket.key)
                };
                let fill = design::pill_fill(crate::views::intent_pill_color(status));
                assert!(
                    output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == fill)),
                    "Canonical status tone missing for {} / {language:?} / {size:?}",
                    status.code()
                );
                let text = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == expected => Some(text),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing {} label at {size:?}", status.code()));
                if text.galley.elided {
                    assert_eq!(text.galley.rows[0].glyphs.last().unwrap().chr, '…');
                }
                assert!(screen.contains_rect(text.galley.rect.translate(text.pos.to_vec2())));
            }
        }
    }
    set_language(Language::German);
}

#[test]
fn integration_activity_replaces_previous_overview_run() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let ticket = s.tickets[0].id;
    let run = s.commands[0].id;
    s.tickets[0].execution_command = Some(run);
    s.tickets[0].status = TicketState::InProgress;
    s.intent_integration_activity.insert(
        ticket,
        factory_protocol::desktop_reads::IntegrationPreview {
            command: Some(run),
            git_commands: vec!["git status".into()],
            runner: None,
        },
    );
    assert_eq!(overview_activity_run(&s, &s.tickets[0]).unwrap().id, run);
    assert!(overview_git_commands(&s, &s.tickets[0]).is_empty());
    s.intent_integration_activity
        .get_mut(&ticket)
        .unwrap()
        .command = None;
    assert!(overview_activity_run(&s, &s.tickets[0]).is_none());
    assert_eq!(
        overview_git_commands(&s, &s.tickets[0]),
        &["git status".to_owned()]
    );
    for status in [
        TicketState::WaitingAcceptance,
        TicketState::TargetMainConfirmed,
    ] {
        s.tickets[0].status = status;
        assert!(overview_activity_run(&s, &s.tickets[0]).is_none());
        assert!(overview_git_commands(&s, &s.tickets[0]).is_empty());
    }
}

#[test]
fn integration_preview_uses_its_own_integrator_instead_of_the_implementer() {
    use factory_protocol::desktop_reads::IntegrationPreview;
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let id = s.tickets[0].id;
    s.tickets[0].execution_command = Some(s.commands[0].id);
    s.tickets[0].status = TicketState::IntegrationRetry;
    s.intent_integration_activity.insert(
        id,
        IntegrationPreview {
            command: None,
            git_commands: vec!["$ git merge-tree --write-tree base source".into()],
            runner: None,
        },
    );
    assert!(
        overview_activity_run(&s, &s.tickets[0]).is_none(),
        "Git work must never show stale Implementer output"
    );
    let mut integrator = s.commands[0].clone();
    integrator.id = CommandId::new();
    integrator.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    let command = integrator.id;
    s.commands.push(integrator);
    s.tickets[0].status = TicketState::IntegrationAgentMerge;
    s.intent_integration_activity.get_mut(&id).unwrap().command = Some(command);
    assert_eq!(
        overview_activity_run(&s, &s.tickets[0]).unwrap().id,
        command
    );
    s.tickets[0].status = TicketState::TargetMainConfirmed;
    assert!(overview_activity_run(&s, &s.tickets[0]).is_none());
}

#[test]
fn overview_tile_renders_git_commands_then_the_integrator_transcript() {
    use factory_protocol::desktop_reads::IntegrationPreview;
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.settings.hide_overview_session_activity = false;
    app.factory_flow.motion = false;
    let s = app.fixture_without_questions();
    s.tickets.truncate(1);
    let ticket = s.tickets[0].id;
    s.tickets[0].execution_command = Some(s.commands[0].id);
    s.tickets[0].status = TicketState::IntegrationRetry;
    s.intent_integration_activity.insert(
        ticket,
        IntegrationPreview {
            command: None,
            git_commands: vec!["$ git merge-tree --write-tree base source".into()],
            runner: None,
        },
    );
    let size = egui::vec2(1600.0, 1000.0);
    let _ = frame(&mut app, size, vec![]);
    let output = frame(&mut app, size, vec![]);
    let text = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let lines = text(&output);
    assert!(
        lines
            .iter()
            .any(|line| line == "$ git merge-tree --write-tree base source"),
        "{lines:?}"
    );
    assert!(lines.iter().any(|line| line == "Git Merge"), "{lines:?}");
    let s = app.fixture_snapshot_mut();
    let mut integrator = s.commands[0].clone();
    integrator.id = CommandId::new();
    integrator.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    let command = integrator.id;
    s.commands.push(integrator);
    s.tickets[0].status = TicketState::IntegrationAgentMerge;
    s.intent_integration_activity
        .get_mut(&ticket)
        .unwrap()
        .command = Some(command);
    app.factory_flow.activity.entry(command).or_default().lines = vec![LayoutJob::simple(
        "Resolving merge conflict".into(),
        activity_font(),
        Color32::LIGHT_GRAY,
        f32::INFINITY,
    )
    .into()];
    let output = frame(&mut app, size, vec![]);
    let lines = text(&output);
    assert!(!lines.iter().any(|line| line == "Integrator"), "{lines:?}");
    assert!(
        lines.iter().any(|line| line == "Resolving merge conflict"),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line == "$ git merge-tree --write-tree base source"),
        "{lines:?}"
    );
}

#[test]
fn acceptance_never_exposes_overview_activity_but_keeps_the_session() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.tickets[0].execution_command = Some(s.commands[0].id);
    s.tickets[0].status = TicketState::InProgress;
    assert!(overview_activity_run(&s, &s.tickets[0]).is_some());
    for status in [
        TicketState::WaitingAcceptance,
        TicketState::TargetMainConfirmed,
    ] {
        s.tickets[0].status = status;
        assert!(current_intent_run(&s, &s.tickets[0]).is_some());
        assert!(overview_activity_run(&s, &s.tickets[0]).is_none());
    }
}

#[test]
fn technical_completion_stays_in_overview_until_acceptance() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.tickets[0].execution_command = Some(s.commands[0].id);
    s.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: s.commands[0].session_id(),
            message_id: agent_message_id(s.commands[0].id),
            phase: AgentPhase::Succeeded,
            summary: INTEGRATION_WAITING_NOTE.into(),
        },
    });
    let wall = 1_000_000;
    let mut flow = FlowState::default();
    s.tickets[0].status = TicketState::Validating;
    flow.observe("server", &s, true, wall - 1);
    assert_eq!(
        lanes(&s, &flow, None)[Stage::Validation as usize]
            .cards
            .len(),
        1
    );
    // Server evidence must not depend on translating or recognizing prose.
    s.tickets[0].routing_note = "Verified by the configured destination".into();
    s.tickets[0].state_changed_unix_ms = wall;
    for status in [
        TicketState::WaitingAcceptance,
        TicketState::TargetMainConfirmed,
    ] {
        s.tickets[0].status = status;
        for elapsed in [0, 119_999, 120_000, 86_400_000] {
            flow.observe("server", &s, true, wall + elapsed);
            let columns = lanes(&s, &flow, None);
            assert!(columns[Stage::Validation as usize].cards.is_empty());
            assert_eq!(columns[Stage::Result as usize].cards.len(), 1);
            assert!(columns[Stage::Result as usize].cards[0].success);
            assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Current);
        }
    }
    s.tickets[0].status = TicketState::Accepted;
    assert!(lanes(&s, &flow, None)
        .iter()
        .all(|lane| lane.cards.is_empty()));
    assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
}

#[test]
fn confirmed_factory_integration_outranks_stale_publication_executions() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.tickets[0].status = TicketState::Done;
    s.tickets[0].routing_note = INTEGRATION_CONFIRMED_NOTE.into();
    s.tickets[0].execution_command = Some(s.commands[0].id);
    for role in [MERGER_ROLE, APPROVED_PUBLICATION_ROLE, "implementer"] {
        s.commands[0].agent_spec.as_mut().unwrap().role = role.into();
        s.commands[0].state = CommandState::Succeeded;
        s.commands[0].result = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: s.commands[0].session_id(),
                message_id: agent_message_id(s.commands[0].id),
                phase: AgentPhase::Succeeded,
                summary: INTEGRATION_WAITING_NOTE.into(),
            },
        });
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
        assert_eq!(tile.stage, Stage::Result);
        assert_eq!(tile.status(&s), crate::tr!("Abgeschlossen"));
        assert!(tile.success && !tile.working && !tile.waiting);
    }
    s.tickets[0].status = TicketState::IntegrationQueued;
    s.tickets[0].routing_note = INTEGRATION_WAITING_NOTE.into();
    assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Current);
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Validation);
}

#[test]
fn queued_reimplementation_outranks_the_previous_merger_phase() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.tickets[0].status = TicketState::ReworkQueued;
    s.tickets[0].execution_command = Some(s.commands[0].id);
    for role in [MERGER_ROLE, APPROVED_PUBLICATION_ROLE] {
        s.commands[0].agent_spec.as_mut().unwrap().role = role.into();
        s.commands[0].state = CommandState::Failed;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Routing);
        assert!(!tile.success);
        assert!(tile.failure.is_none() && !tile.waiting);
        assert_eq!(tile.status(&s), TicketState::ReworkQueued.label_de());
    }
}

#[test]
fn three_running_intents_and_three_waiting_intents_do_not_make_six_implementers() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    let template = s.tickets[0].clone();
    s.tickets.clear();
    for status in [
        TicketState::InProgress,
        TicketState::InProgress,
        TicketState::InProgress,
        TicketState::ReworkQueued,
        TicketState::ReworkQueued,
        TicketState::RecoveryQueued,
    ] {
        let mut ticket = template.clone();
        ticket.id = TicketId::new();
        ticket.status = status;
        s.tickets.push(ticket);
    }
    let columns = lanes(&s, &FlowState::default(), Some(template.project_id));
    assert_eq!(columns[0].cards.len(), 3);
    assert_eq!(columns[1].cards.len(), 3);
    assert_eq!(
        columns.iter().map(|lane| lane.cards.len()).sum::<usize>(),
        6,
        "Queued intents must remain visible, not disappear behind a count limit"
    );
}
