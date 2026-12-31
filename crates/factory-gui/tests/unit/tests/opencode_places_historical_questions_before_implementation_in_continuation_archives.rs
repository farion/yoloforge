#[test]
fn opencode_places_historical_questions_before_implementation_in_continuation_archives() {
    use crate::conversation::{ordered_messages, transcript_rows, TranscriptRow};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.command_id = snapshot.commands[0].id;
    question.session_id = agent_session_id(root);
    question.state = QuestionState::Answered;
    question.external.kind = QuestionKind::Form;
    question.external.external_id = "frm_question".into();
    question.external.payload = json!({"title":"Questions","fields":[
        {"title":"Einsatzbereich","description":"Wo soll Claude verfügbar sein?"},
        {"title":"Auswahl","description":"Soll die Auswahl explizit sein?"}
    ]});
    let followup = CommandId::new();
    let row = |sequence, message| {
        (
            followup,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let implementation = row(
        3,
        json!({"id":"implementation","type":"assistant","time":{"created":30},"text":"Implementiert."}),
    );
    let intro = row(
        1,
        json!({"id":"intro","type":"user","time":{"created":10},"text":"Plane die Integration."}),
    );
    let ask = row(
        2,
        json!({"id":"ask","type":"assistant","content":[
            {"type":"tool","id":"call_question","name":"functions.question","state":{"input":{"questions":[
                {"header":"Einsatzbereich","question":"Wo soll Claude verfügbar sein?"},
                {"header":"Auswahl","question":"Soll die Auswahl explizit sein?"}
            ]}}}
        ]}),
    );
    // Neither the continuation's archive owner nor a late receipt should
    // outrank the native question call. Without its page, use the receipt.
    for (observed, middle) in [(Some(99), Some(ask)), (Some(20), None)] {
        snapshot.questions[0].observed_unix_ms = observed;
        let entries = ordered_messages(
            [Some(implementation.clone()), Some(intro.clone()), middle]
                .into_iter()
                .flatten(),
            false,
            None,
        );
        let rows = transcript_rows(entries, Some(snapshot), root, None);
        let keys = rows
            .iter()
            .map(|row| match row {
                TranscriptRow::Message(_, message) => message.message["id"].as_str().unwrap(),
                TranscriptRow::Question(_) => "question",
                _ => panic!("unexpected row"),
            })
            .collect::<Vec<_>>();
        assert_eq!(
            keys,
            if observed == Some(99) {
                vec!["intro", "ask", "question", "implementation"]
            } else {
                vec!["intro", "question", "implementation"]
            }
        );
    }
}

#[test]
fn websearch_provider_consent_precedes_search_results_and_final_reply_after_archive_recovery() {
    use crate::conversation::{DisplayRow, TranscriptRow};
    use std::collections::BTreeMap;
    for collection in ["content", "parts"] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let command = snapshot.commands[0].clone();
        let root = command.session_root();
        snapshot.questions.truncate(1);
        let q = &mut snapshot.questions[0];
        q.command_id = command.id;
        q.session_id = command.session_id();
        q.state = QuestionState::Answered;
        q.external.kind = QuestionKind::Form;
        q.external.external_id = "frm_provider_without_tool_id".into();
        q.external.payload = json!({"title":"Web Search","metadata":{"kind":"websearch.provider"},
            "fields":[{"key":"choice","type":"string","description":"Allow web search?",
                "options":[{"value":"allow","label":"Allow search"}]}]});
        q.answer = Some(json!({"choice":"allow"}));
        let question = q.clone();
        let entry = |sequence, message| {
            (
                command.id,
                Arc::new(ArchivedMessage {
                    sequence,
                    sample_revision: 1,
                    captured_unix_ms: sequence,
                    message,
                }),
            )
        };
        let search = json!({"id":"msg_search","type":"assistant",(collection):[
            {"id":"call_search","type":"tool","name":"websearch","state":{"status":"completed",
                "input":{"query":"Claude auth"},"metadata":{"provider":"parallel"},
                "content":[{"type":"text","text":"Original search result"}]}}]});
        let entries = vec![
            entry(
                1,
                json!({"id":"intro","type":"assistant","text":"I will check the docs."}),
            ),
            entry(2, search.clone()),
            entry(
                3,
                json!({"id":"final","type":"assistant","text":"Final answer"}),
            ),
        ];
        for cached in [false, true] {
            let history = if cached {
                snapshot.questions.clear();
                BTreeMap::from([(question.id, question.clone())])
            } else {
                BTreeMap::new()
            };
            let rows = crate::conversation::transcript_rows_with_history(
                entries.clone(),
                Some(snapshot),
                root,
                None,
                &history,
            );
            assert!(
                matches!(rows.as_slice(),[TranscriptRow::Message(_,intro),TranscriptRow::Question(q),
                TranscriptRow::Message(_,tool),TranscriptRow::Message(_,reply)]
                if intro.message["id"]=="intro" && q.id==question.id && tool.message==search && reply.message["id"]=="final")
            );
            let display = crate::conversation::display_rows(&rows, false);
            let consent = display
                .iter()
                .position(|row| matches!(row, DisplayRow::Original(TranscriptRow::Question(_))))
                .unwrap();
            let tool = display
                .iter()
                .position(|row| matches!(row, DisplayRow::Activity(_)))
                .unwrap();
            let reply = display
                .iter()
                .position(|row| {
                    matches!(row,DisplayRow::Original(TranscriptRow::Message(_,m))
                if m.message["id"]=="final")
                })
                .unwrap();
            assert!(consent < tool && tool < reply);
        }
    }
}

#[test]
fn discussion_followup_archives_keep_answered_questions_before_the_agent_reply() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.state = QuestionState::Answered;
    question.external.kind = QuestionKind::Form;
    question.external.external_id = "form_id_different_from_call_id".into();
    question.external.payload = json!({
        "metadata": {"tool": {"messageID": "msg_question", "id": "call_question"}}
    });
    let followup = CommandId::new();
    // Both loading just the latest archive and merging overlapping archives must work.
    for overlapping in [false, true] {
        let entry = |sequence, message| {
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            })
        };
        let question_message = json!({"id":"msg_question","type":"assistant","content":[
            {"id":"call_question","type":"tool","name":"question","state":{"input":{}}}
        ]});
        let mut entries = Vec::new();
        if overlapping {
            entries.push((root, entry(1, question_message.clone())));
        }
        entries.push((followup, entry(2, question_message)));
        entries.push((followup, entry(3, json!({
            "id":"msg_reply","type":"assistant","text":"Keine weitere Frage. Bereit zur Umsetzung."
        }))));
        let entries = crate::conversation::ordered_messages(entries.into_iter(), false, None);
        let rows = crate::conversation::transcript_rows(entries, Some(snapshot), root, None);
        use crate::conversation::TranscriptRow;
        assert!(
            matches!(
                rows.as_slice(),
                [
                    TranscriptRow::Message(_, _),
                    TranscriptRow::Question(_),
                    TranscriptRow::Message(_, _)
                ]
            ),
            "Old answered questions must not appear after the latest reply"
        );
    }
}

#[test]
fn opencode_question_rows_are_execution_scoped_stable_and_invalidate_on_answer_updates() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    let command = snapshot.commands[0].id;
    snapshot.questions.truncate(1);
    let question = snapshot.questions[0].clone();
    let mut foreign = question.clone();
    foreign.id = QuestionId::new();
    foreign.session_id = agent_session_id(CommandId::new());
    snapshot.questions.push(foreign);
    let entry = |sequence, body| {
        Arc::new(ArchivedMessage {
            sequence,
            sample_revision: 1,
            captured_unix_ms: sequence,
            message: body,
        })
    };
    let entries = vec![
        (
            command,
            entry(
                1,
                json!({"id":"tool","type":"assistant","content":[
                    {"type":"tool","id":question.external.external_id,"name":"question","state":{"input":{}}}
                ]}),
            ),
        ),
        (
            command,
            entry(
                2,
                json!({"id":"after","type":"assistant","text":"After the answer"}),
            ),
        ),
    ];
    let rows = crate::conversation::transcript_rows(entries.clone(), Some(snapshot), root, None);
    assert_eq!(rows.len(), 3);
    assert!(
        matches!(&rows[1], crate::conversation::TranscriptRow::Question(q) if q.id == question.id)
    );
    let old_key = rows[1].key();
    snapshot.questions[0].update_seq.0 += 1;
    snapshot.questions[0].state = QuestionState::AnswerQueued;
    snapshot.questions[0].answer = Some(json!({"color":"blue"}));
    let updated =
        crate::conversation::transcript_rows(entries.clone(), Some(snapshot), root, Some(command));
    assert_ne!(
        updated[1].key(),
        old_key,
        "Answer changes must invalidate virtual row heights"
    );
    let selected_other =
        crate::conversation::transcript_rows(vec![], Some(snapshot), root, Some(CommandId::new()));
    assert!(selected_other.is_empty());
    assert_eq!(
        crate::conversation::transcript_rows(entries, None, root, None).len(),
        2
    );
}

#[test]
fn opencode_question_answers_show_pending_delivery_and_permissions_without_hidden_values() {
    let app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.payload = json!({"title":"Questions","fields":[
        {"key":"color","title":"Pick a color","options":[{"value":"blue","label":"Blue option"}]},
        {"key":"secret","title":"Hidden field","hidden":true}
    ]});
    question.answer = Some(json!({"color":"blue","secret":"HIDDEN_SECRET"}));
    let ctx = app.backend.context().clone();
    for state in [
        QuestionState::Pending,
        QuestionState::AnswerQueued,
        QuestionState::Answered,
        QuestionState::Rejected,
        QuestionState::Unknown,
    ] {
        question.state = state;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| crate::conversation::question(ui, &question, None));
        });
        let label = if state == QuestionState::Unknown {
            crate::tr!("Antwort gespeichert")
        } else {
            question_status(state)
        };
        if matches!(
            state,
            QuestionState::Answered | QuestionState::Unknown | QuestionState::Pending
        ) {
            let color = if state == QuestionState::Pending {
                crate::app::PURPLE
            } else {
                crate::app::MUTED
            };
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == label && text.galley.job.sections[0].format.color == color)));
        }
        let text = frame_text(&output);
        assert!(text.iter().any(|line| line == "Pick a color"));
        assert!(text.iter().any(|line| line == "Blue option"));
        assert!(text.iter().any(|line| line == label), "{text:?}");
        assert!(!text
            .iter()
            .any(|line| line == crate::tr!("Zustellung ungeklärt")));
        assert!(!text
            .iter()
            .any(|line| line.contains("HIDDEN_SECRET") || line.contains("Hidden field")));
    }
    question.answer = None;
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default()
            .show(ctx, |ui| crate::conversation::question(ui, &question, None));
    });
    let text = frame_text(&output);
    assert!(
        text.iter()
            .any(|line| line == crate::tr!("Nicht mehr offen")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|line| line == crate::tr!("Keine Antwort gespeichert.")),
        "{text:?}"
    );
    question.external.kind = QuestionKind::Permission;
    question.external.payload =
        json!({"title":"Run tests?","permission":"shell","metadata":{"command":"cargo test"}});
    question.answer = Some(json!({"decision":"once"}));
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default()
            .show(ctx, |ui| crate::conversation::question(ui, &question, None));
    });
    let text = frame_text(&output);
    assert!(text.iter().any(|line| line == crate::tr!("Einmal erlaubt")));
    assert!(text.iter().any(|line| line.contains("cargo test")));
}

#[test]
fn opencode_shows_the_runner_failure_but_recovery_only_appears_in_intent_details() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    let root = command.session_root();
    let mut agent = command.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Failed;
    agent.summary = "Prepared workspace identity could not be verified".into();
    command.state = CommandState::Failed;
    command.result = Some(CommandOutput::Agent { agent });
    snapshot.tickets[0].execution_command = Some(root);
    snapshot.tickets[0].prompt = Some("Ursprünglicher Prompt trotz Startfehler".into());
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    let ticket = snapshot.tickets[0].id;
    let reason = "Die automatische Fortsetzung ist fehlgeschlagen.";
    snapshot.intent_problems.push(IntentProblem {
        ticket_id: ticket,
        command_id: root,
        reason: reason.into(),
        solution: None,
        mcp: None,
    });
    app.view_intent_run(ticket, Some(root));
    complete_session_archive_reads(&mut app);
    let draw = |app: &mut App| {
        let output = shell_frame(app, egui::vec2(1100.0, 700.0), vec![]);
        frame_text(&output)
    };
    let text = draw(&mut app);
    assert!(
        text.iter()
            .any(|line| line.contains("Worktree dieser Session")),
        "{text:?}"
    );
    assert!(
        text.iter().any(|line| line == "Factory · Fehlgeschlagen"),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|line| line.contains("Ursprünglicher Prompt trotz Startfehler")),
        "{text:?}"
    );
    let retry = crate::tr!("Erneut einreihen");
    assert!(
        !text.iter().any(|line| line == reason || line == retry),
        "{text:?}"
    );
    assert!(app.dialog.is_none());

    app.navigate(Target::IntentProblem(project, ticket));
    assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
    let text = draw(&mut app);
    assert!(text.iter().any(|line| line == reason), "{text:?}");
    assert!(text.iter().any(|line| line == retry), "{text:?}");
    assert!(app.dialog.is_none());
}

fn opencode_indicator(ctx: &egui::Context) -> (egui::Rect, bool) {
    ctx.data(|d| d.get_temp(egui::Id::new("test-opencode-working")))
        .unwrap()
}

#[test]
fn opencode_points_stay_visible_after_work_and_archived_errors_are_readable() {
    let mut app = fixture();
    app.online = true;
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    app.open_session(app.settings.project.unwrap(), command);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let frame = |app: &mut App, events| {
        time.set(time.get() + 0.25);
        ctx.run(
            egui::RawInput {
                time: Some(time.get()),
                ..frame_input(egui::vec2(1100.0, 700.0), events)
            },
            |ctx| {
                app.draw_shell(ctx);
                crate::conversation::show_transcript_dialog(ctx);
            },
        )
    };
    let _ = frame(&mut app, vec![]);
    let _ = frame(&mut app, vec![]);
    let (dots, active) = opencode_indicator(&ctx);
    assert!(active);
    let progress = Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0]
        .agent_progress
        .take();
    let _ = frame(&mut app, vec![]);
    assert_eq!(
        opencode_indicator(&ctx),
        (dots, true),
        "Missing progress does not prove completion"
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress = progress;
    let message = |sequence, body| {
        Arc::new(ArchivedMessage {
            sequence,
            sample_revision: 1,
            captured_unix_ms: sequence,
            message: body,
        })
    };
    app.tabs[0].archives.insert(
        command,
        vec![
            message(
                1,
                json!({"id":"old-end","type":"idle","outcome":"succeeded"}),
            ),
            message(
                2,
                json!({"id":"current-prompt","type":"user","text":"Continue"}),
            ),
            message(
                3,
                json!({"id":"patch","type":"assistant","content":[
                    {"type":"tool","name":"patch","state":{"status":"streaming"}}
                ]}),
            ),
        ],
    );
    let text = frame_text(&frame(&mut app, vec![]));
    assert!(
        text.iter()
            .any(|s| s == &format!("+ {}", crate::tr!("1 Änderung"))),
        "{text:?}"
    );
    assert!(!text.iter().any(|s| s.starts_with("$ patch")), "{text:?}");
    assert_eq!(opencode_indicator(&ctx), (dots, true));
    app.tabs[0].archives.get_mut(&command).unwrap().extend([
        message(4, json!({"id":"empty","type":"assistant","content":[]})),
        message(
            5,
            json!({"id":"error","type":"assistant","error":{
                "message":"Model provider rejected the request (HTTP 200)",
                "response":{"body":"RAW_GATEWAY_JSON"}
            }}),
        ),
        message(6, json!({"id":"end","type":"idle","outcome":"failed"})),
    ]);
    let mut text = vec![];
    let output = frame(&mut app, vec![]);
    assert_eq!(opencode_indicator(&ctx), (dots, false));
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect)
        if dots.contains_rect(rect.rect) && rect.rect.size() == egui::Vec2::splat(3.0)
            && rect.fill == egui::Color32::from_rgb(48, 64, 102)))
            .count(),
        8
    );
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(
        text.iter()
            .any(|s| s.contains("ChatGPT hat keinen Model-Stream geliefert")),
        "{text:?}"
    );
    assert!(
        !text.iter().any(|s| s.contains("RAW_GATEWAY_JSON")),
        "{text:?}"
    );
    assert!(!text
        .iter()
        .any(|s| s.contains("Noch kein Nachrichtentext")
            || s.contains("Ausführung mit Fehler beendet")));

    let click_label = |app: &mut App, output: &egui::FullOutput, label: &str| {
        let (pos, clip) = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some((t.pos + t.galley.size() * 0.5, s.clip_rect))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {label}"));
        assert!(clip.contains(pos), "{label}: {pos:?} outside {clip:?}");
        for event in click_events(pos) {
            frame(app, vec![event]);
        }
        frame(app, vec![])
    };
    let notice = text
        .iter()
        .find(|s| s.contains("ChatGPT hat keinen Model-Stream geliefert"))
        .unwrap()
        .clone();
    let details = click_label(&mut app, &output, &notice);
    let text = frame_text(&details);
    let header = text
        .iter()
        .position(|s| s == crate::tr!("Technische Details"))
        .unwrap_or_else(|| panic!("Missing technical details dialog: {text:?}"));
    assert!(
        text[header + 1..].iter().any(|s| s
            .contains("Model provider rejected the request (HTTP 200)")
            && s.contains("body: RAW_GATEWAY_JSON")),
        "Original native errors remain readable: {text:?}"
    );
}
