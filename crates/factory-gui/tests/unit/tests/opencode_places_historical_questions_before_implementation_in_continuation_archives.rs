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
    let row = |sequence, message| (followup, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message,
    }));
    let implementation = row(3, json!({"id":"implementation","type":"assistant","time":{"created":30},"text":"Implementiert."}));
    let intro = row(1, json!({"id":"intro","type":"user","time":{"created":10},"text":"Plane die Integration."}));
    let ask = row(2, json!({"id":"ask","type":"assistant","content":[
        {"type":"tool","id":"call_question","name":"functions.question","state":{"input":{"questions":[
            {"header":"Einsatzbereich","question":"Wo soll Claude verfügbar sein?"},
            {"header":"Auswahl","question":"Soll die Auswahl explizit sein?"}
        ]}}}
    ]}));
    // Neither the continuation's archive owner nor a late receipt should
    // outrank the native question call. Without its page, use the receipt.
    for (observed, middle) in [(Some(99), Some(ask)), (Some(20), None)] {
        snapshot.questions[0].observed_unix_ms = observed;
        let entries = ordered_messages([Some(implementation.clone()), Some(intro.clone()), middle]
            .into_iter().flatten(), false, None);
        let rows = transcript_rows(entries, Some(snapshot), root, None);
        let keys = rows.iter().map(|row| match row {
            TranscriptRow::Message(_, message) => message.message["id"].as_str().unwrap(),
            TranscriptRow::Question(_) => "question",
            _ => panic!("unexpected row"),
        }).collect::<Vec<_>>();
        assert_eq!(keys, if observed == Some(99) { vec!["intro", "ask", "question", "implementation"] }
                         else { vec!["intro", "question", "implementation"] });
    }
}

#[test]
fn websearch_provider_consent_precedes_search_results_and_final_reply_after_archive_recovery() {
    use crate::conversation::{TranscriptRow,DisplayRow};
    use std::collections::BTreeMap;
    for collection in ["content","parts"] {
        let mut app=fixture();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let command=snapshot.commands[0].clone();let root=command.session_root();
        snapshot.questions.truncate(1);
        let q=&mut snapshot.questions[0];
        q.command_id=command.id;q.session_id=command.session_id();
        q.state=QuestionState::Answered;q.external.kind=QuestionKind::Form;
        q.external.external_id="frm_provider_without_tool_id".into();
        q.external.payload=json!({"title":"Web Search","metadata":{"kind":"websearch.provider"},
            "fields":[{"key":"choice","type":"string","description":"Allow web search?",
                "options":[{"value":"allow","label":"Allow search"}]}]});
        q.answer=Some(json!({"choice":"allow"}));
        let question=q.clone();
        let entry=|sequence,message|(command.id,Arc::new(ArchivedMessage {
            sequence,sample_revision:1,captured_unix_ms:sequence,message,
        }));
        let search=json!({"id":"msg_search","type":"assistant",(collection):[
            {"id":"call_search","type":"tool","name":"websearch","state":{"status":"completed",
                "input":{"query":"Claude auth"},"metadata":{"provider":"parallel"},
                "content":[{"type":"text","text":"Original search result"}]}}]});
        let entries=vec![entry(1,json!({"id":"intro","type":"assistant","text":"I will check the docs."})),
            entry(2,search.clone()),entry(3,json!({"id":"final","type":"assistant","text":"Final answer"}))];
        for cached in [false,true] {
            let history=if cached {snapshot.questions.clear();BTreeMap::from([(question.id,question.clone())])}
                else {BTreeMap::new()};
            let rows=crate::conversation::transcript_rows_with_history(entries.clone(),Some(snapshot),root,None,&history);
            assert!(matches!(rows.as_slice(),[TranscriptRow::Message(_,intro),TranscriptRow::Question(q),
                TranscriptRow::Message(_,tool),TranscriptRow::Message(_,reply)]
                if intro.message["id"]=="intro" && q.id==question.id && tool.message==search && reply.message["id"]=="final"));
            let display=crate::conversation::display_rows(&rows,false);
            let consent=display.iter().position(|row|matches!(row,DisplayRow::Original(TranscriptRow::Question(_)))).unwrap();
            let tool=display.iter().position(|row|matches!(row,DisplayRow::Activity(_))).unwrap();
            let reply=display.iter().position(|row|matches!(row,DisplayRow::Original(TranscriptRow::Message(_,m))
                if m.message["id"]=="final")).unwrap();
            assert!(consent<tool && tool<reply);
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
        let entry = |sequence, message| Arc::new(ArchivedMessage {
            sequence, sample_revision: 1, captured_unix_ms: sequence, message,
        });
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
        assert!(matches!(rows.as_slice(), [
            TranscriptRow::Message(_, _), TranscriptRow::Question(_), TranscriptRow::Message(_, _)
        ]), "Old answered questions must not appear after the latest reply");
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
    let entry = |sequence, body| Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message: body,
    });
    let entries = vec![
        (command, entry(1, json!({"id":"tool","type":"assistant","content":[
            {"type":"tool","id":question.external.external_id,"name":"question","state":{"input":{}}}
        ]}))),
        (command, entry(2, json!({"id":"after","type":"assistant","text":"After the answer"}))),
    ];
    let rows = crate::conversation::transcript_rows(entries.clone(), Some(snapshot), root, None);
    assert_eq!(rows.len(), 3);
    assert!(matches!(&rows[1], crate::conversation::TranscriptRow::Question(q) if q.id == question.id));
    let old_key = rows[1].key();
    snapshot.questions[0].update_seq.0 += 1;
    snapshot.questions[0].state = QuestionState::AnswerQueued;
    snapshot.questions[0].answer = Some(json!({"color":"blue"}));
    let updated = crate::conversation::transcript_rows(entries.clone(), Some(snapshot), root, Some(command));
    assert_ne!(updated[1].key(), old_key, "Answer changes must invalidate virtual row heights");
    let selected_other = crate::conversation::transcript_rows(vec![], Some(snapshot), root, Some(CommandId::new()));
    assert!(selected_other.is_empty());
    assert_eq!(crate::conversation::transcript_rows(entries, None, root, None).len(), 2);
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
    for state in [QuestionState::Pending, QuestionState::AnswerQueued, QuestionState::Answered,
        QuestionState::Rejected, QuestionState::Unknown] {
        question.state = state;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| crate::conversation::question(ui, &question, None));
        });
        let label = if state == QuestionState::Unknown { crate::tr!("Antwort gespeichert") } else { question_status(state) };
        if matches!(state, QuestionState::Answered | QuestionState::Unknown | QuestionState::Pending) {
            let color = if state == QuestionState::Pending { crate::app::PURPLE } else { crate::app::MUTED };
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == label && text.galley.job.sections[0].format.color == color)));
        }
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|line| line == "Pick a color"));
        assert!(text.iter().any(|line| line == "Blue option"));
        assert!(text.iter().any(|line| line == label), "{text:?}");
        assert!(!text.iter().any(|line| line == crate::tr!("Zustellung ungeklärt")));
        assert!(!text.iter().any(|line| line.contains("HIDDEN_SECRET") || line.contains("Hidden field")));
    }
    question.answer = None;
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| crate::conversation::question(ui, &question, None));
    });
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == crate::tr!("Nicht mehr offen")), "{text:?}");
    assert!(text.iter().any(|line| line == crate::tr!("Keine Antwort gespeichert.")), "{text:?}");
    question.external.kind = QuestionKind::Permission;
    question.external.payload = json!({"title":"Run tests?","permission":"shell","metadata":{"command":"cargo test"}});
    question.answer = Some(json!({"decision":"once"}));
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| crate::conversation::question(ui, &question, None));
    });
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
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
        ticket_id: ticket, command_id: root, reason: reason.into(), solution: None, mcp: None,
    });
    app.view_intent_run(ticket, Some(root));
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let text = draw(&mut app);
    assert!(text.iter().any(|line| line.contains("Worktree dieser Session")), "{text:?}");
    assert!(text.iter().any(|line| line == "Factory · Fehlgeschlagen"), "{text:?}");
    assert!(text.iter().any(|line| line.contains("Ursprünglicher Prompt trotz Startfehler")), "{text:?}");
    let retry = crate::tr!("Erneut einreihen");
    assert!(!text.iter().any(|line| line == reason || line == retry), "{text:?}");
    assert!(app.dialog.is_none());

    app.navigate(Target::IntentProblem(project, ticket));
    assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
    let text = draw(&mut app);
    assert!(text.iter().any(|line| line == reason), "{text:?}");
    assert!(text.iter().any(|line| line == retry), "{text:?}");
    assert!(app.dialog.is_none());
}

fn opencode_indicator(ctx: &egui::Context) -> (egui::Rect, bool) {
    ctx.data(|d| d.get_temp(egui::Id::new("test-opencode-working"))).unwrap()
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
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
            events, time: Some(time.get()), ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            crate::conversation::show_transcript_dialog(ctx);
        })
    };
    let _ = frame(&mut app, vec![]);
    let _ = frame(&mut app, vec![]);
    let (dots, active) = opencode_indicator(&ctx);
    assert!(active);
    let progress = Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress.take();
    let _ = frame(&mut app, vec![]);
    assert_eq!(opencode_indicator(&ctx), (dots, true), "Missing progress does not prove completion");
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress = progress;
    let message = |sequence, body| Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message: body,
    });
    app.tabs[0].archives.insert(command, vec![
        message(1, json!({"id":"old-end","type":"idle","outcome":"succeeded"})),
        message(2, json!({"id":"current-prompt","type":"user","text":"Continue"})),
        message(3, json!({"id":"patch","type":"assistant","content":[
            {"type":"tool","name":"patch","state":{"status":"streaming"}}
        ]})),
    ]);
    let mut text = vec![];
    for shape in frame(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|s| s == &format!("+ {}", crate::tr!("1 Änderung"))), "{text:?}");
    assert!(!text.iter().any(|s| s.starts_with("$ patch")), "{text:?}");
    assert_eq!(opencode_indicator(&ctx), (dots, true));
    app.tabs[0].archives.get_mut(&command).unwrap().extend([
        message(4, json!({"id":"empty","type":"assistant","content":[]})),
        message(5, json!({"id":"error","type":"assistant","error":{
            "message":"Model provider rejected the request (HTTP 200)",
            "response":{"body":"RAW_GATEWAY_JSON"}
        }})),
        message(6, json!({"id":"end","type":"idle","outcome":"failed"}))
    ]);
    let mut text = vec![];
    let output = frame(&mut app, vec![]);
    assert_eq!(opencode_indicator(&ctx), (dots, false));
    assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect)
        if dots.contains_rect(rect.rect) && rect.rect.size() == egui::Vec2::splat(3.0)
            && rect.fill == egui::Color32::from_rgb(48, 64, 102))).count(), 8);
    for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|s| s.contains("ChatGPT hat keinen Model-Stream geliefert")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains("RAW_GATEWAY_JSON")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains("Noch kein Nachrichtentext") || s.contains("Ausführung mit Fehler beendet")));

    let click_label = |app: &mut App, output: &egui::FullOutput, label: &str| {
        let (pos, clip) = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some((t.pos + t.galley.size() * 0.5, s.clip_rect)),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing {label}"));
        assert!(clip.contains(pos), "{label}: {pos:?} outside {clip:?}");
        for event in click_events(pos) { frame(app, vec![event]); }
        frame(app, vec![])
    };
    let notice = text.iter().find(|s| s.contains("ChatGPT hat keinen Model-Stream geliefert")).unwrap().clone();
    let details = click_label(&mut app, &output, &notice);
    let mut text = vec![];
    for shape in details.shapes { shape_text(&shape.shape, &mut text); }
    let header = text.iter().position(|s| s == crate::tr!("Technische Details"))
        .unwrap_or_else(|| panic!("Missing technical details dialog: {text:?}"));
    assert!(text[header + 1..].iter().any(|s| s.contains("Model provider rejected the request (HTTP 200)")
        && s.contains("body: RAW_GATEWAY_JSON")), "Original native errors remain readable: {text:?}");
}

#[test]
fn completed_intent_shows_its_result_without_the_followup_working_indicator() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    let root = command.id;
    let mut followup = command.clone();
    followup.id = CommandId::new();
    followup.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root, previous_command_id: root,
    });
    followup.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let followup_id = followup.id;
    let answer = "Die vereinbarte Änderung ist umgesetzt.";
    // The terminal result can arrive before the final archive page, and the
    // cached progress can still say Running.
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent { agent: AgentProgress {
        phase: AgentPhase::Succeeded, summary: answer.into(),
        ..command.agent_progress.clone().unwrap()
    }});
    snapshot.commands.push(followup);
    app.open_intent_execution(project, root, root);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let frame = |app: &mut App| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 850.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let text = frame(&mut app);
    assert!(!text.iter().any(|s| s == crate::tr!("Abgeschlossen")), "{text:?}");
    assert!(text.iter().any(|s| s == answer), "{text:?}");
    assert!(!opencode_indicator(&ctx).1);
    app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"answer","type":"assistant","finish":"stop","text":answer}),
    })]);
    app.tabs[0].archives.insert(followup_id, vec![Arc::new(ArchivedMessage {
        sequence: 2, sample_revision: 1, captured_unix_ms: 2,
        message: json!({"id":"followup-input","type":"user","text":"Ein weiterer Prompt derselben Session"}),
    })]);
    let text = frame(&mut app);
    // The sidebar is hidden; only the archived answer should be shown.
    assert_eq!(text.iter().filter(|s| s.as_str() == answer).count(), 1, "{text:?}");
    assert!(text.iter().any(|s| s == "Ein weiterer Prompt derselben Session"), "{text:?}");
    assert!(!text.iter().any(|s| s == "Gesamte Session anzeigen"));

    app.open_session(project, root);
    let _ = frame(&mut app);
    assert!(opencode_indicator(&ctx).1);
    app.tabs[0].statuses.insert(followup_id, ArchiveStatus {
        session_id: agent_session_id(root), revision: 1, captured_unix_ms: 1, final_scan_complete: true,
    });
    let _ = frame(&mut app);
    assert!(!opencode_indicator(&ctx).1);
}

#[test]
fn published_intent_opens_the_implementer_history_and_can_page_back() {
    use crate::backend::{ArchiveRead, Event};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    let root = s.commands[0].id;
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    for n in 1..10 {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.created_unix_ms = n;
        command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: root, previous_command_id: s.commands.last().unwrap().id,
        });
        s.commands.push(command);
    }
    let mut delivery = s.commands[0].clone();
    delivery.id = CommandId::new();
    let last = s.commands.last_mut().unwrap();
    let source = last.id;
    let mut source_result = last.agent_progress.clone().unwrap();
    source_result.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot für den Review gesichert.\n\nAgentenergebnis:\nAntwort aus Ausführung 10.");
    last.result = Some(CommandOutput::Agent { agent: source_result });
    let spec = delivery.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
    let mut agent = delivery.agent_progress.clone().unwrap();
    agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGeprüfter Snapshot auf dem Zielbranch bestätigt.");
    delivery.result = Some(CommandOutput::Agent { agent });
    s.tickets[0].execution_command = Some(delivery.id);
    s.tickets[0].status = TicketState::Done;
    let ticket = s.tickets[0].id;
    let executions = s.commands.iter().map(|c| c.id).collect::<Vec<_>>();
    s.commands.push(delivery.clone());
    assert!(session_intents(s, root, None).iter().any(|t| t.id == ticket),
        "The published Intent belongs in the original session, not just in the Merger run");

    app.task_filter = TaskBucket::Archive.index();
    let ctx = app.backend.context().clone();
    let input = |events| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 1080.0))),
        events, ..Default::default()
    };
    let render = |app: &mut App, events| {
        let mut text = vec![];
        for shape in ctx.run(input(events), |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        }).shapes {
            shape_text(&shape.shape, &mut text);
        }
        text
    };
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let card = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-card", ticket)))).unwrap();
    let pos = card.left_center() + egui::vec2(6.0, 0.0);
    let _ = render(&mut app, click_events(pos));
    assert!(app.dialog.is_none());
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    assert_eq!(app.tabs[0].selected_execution, None);
    let before_archive = render(&mut app, vec![]);
    assert!(!before_archive.iter().any(|s| s == "Antwort aus Ausführung 10."), "{before_archive:?}");
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-history-skeleton"))).is_some(),
        "The initial read replaces result previews with the skeleton");
    assert!(!before_archive.iter().any(|s| s.contains(PUBLICATION_PREPARED_PREFIX)), "{before_archive:?}");

    app.tabs[0].next_poll = std::time::Instant::now();
    app.poll_tabs();
    for (index, &id) in executions.iter().rev().enumerate() {
            if index > 0 { app.load_older_archive(0); }
            assert_eq!(app.tabs[0].loading.len(), 1);
            let (request, mode) = app.tabs[0].loading[&id];
            assert_eq!(mode, if index == 0 { ArchiveRead::Latest } else { ArchiveRead::Older(None) });
            let sequence = 1 + executions.iter().position(|c| *c == id).unwrap() as u64;
            app.backend.emit_for_test(Event::Archive(id, request, mode, Ok(Box::new(ArchiveWindow {
                status: Some(ArchiveStatus { session_id: agent_session_id(root), revision: 1,
                    captured_unix_ms: sequence, final_scan_complete: true }),
                entries: vec![ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence,
                    message: json!({"id":format!("msg_{sequence}"),"type":"assistant","finish":"stop",
                        "text":format!("Antwort aus Ausführung {sequence}."),
                        "model":{"id":"gpt-test"}, "time":{"created":0,"completed":4200},
                        "tokens":{"output":181}}) }],
                next_after: sequence, next_before: None, latest_sequence: sequence, more_newer: false, positions: Default::default(),
            }))));
        app.receive();
    }
    assert_eq!(app.tabs[0].archives.len(), executions.len());
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    assert!(app.dialog.is_none());
    assert_eq!(app.active_tab, 1);
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let text = render(&mut app, vec![]);
    for sequence in 1..=executions.len() {
        assert!(text.contains(&format!("Antwort aus Ausführung {sequence}.")), "{text:?}");
    }
    assert!(text.iter().any(|s| s.starts_with("gpt-test · 4.2s · ") && s.ends_with(" · Worktree integriert")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains(PUBLICATION_CONFIRMED_PREFIX)), "{text:?}");
    assert!(app.session_prompts.contains_key(&root));
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))), Some(false),
        "A server without discussion-prompt support cannot accept a prompt from the archive");
    assert!(app.settings.pending.is_empty());

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut merger = delivery.clone();
    merger.id = CommandId::new();
    merger.agent_spec.as_mut().unwrap().prompt = format!("{MERGE_PARENT_PREFIX}{}\nResolve conflict", delivery.id);
    s.tickets[0].execution_command = Some(merger.id);
    s.commands.push(merger);
    assert_eq!(task_session_command(s, &s.tickets[0]).unwrap().id, source);
    assert!(!can_prompt_session(s, project, root));
    let text = render(&mut app, vec![]);
    assert!(!text.iter().any(|s| s.contains("braucht weitere Arbeit einen neuen Intent")), "{text:?}");

    app.view_intent_run(ticket, Some(source));
    assert_eq!(app.tabs[0].selected_execution, Some(source));
    app.view_intent(ticket);
    assert_eq!(app.tabs[0].selected_execution, None);

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.tickets[0].routing_note = INTEGRATION_CHECKOUT_BLOCKED_NOTE.into();
    let Some(CommandOutput::Agent { agent }) = &mut s.commands.last_mut().unwrap().result else { panic!("Missing Merger result") };
    agent.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\n{LOCAL_PUBLICATION_OVERLAP}: test.rs");
    assert_eq!(task_session_command(s, &s.tickets[0]).unwrap().id, source);
    let merger = s.commands.last().unwrap().id;
    app.view_intent(ticket);
    assert!(app.dialog.is_none());
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(merger));
    complete_session_archive_reads(&mut app);
    let request = app.next_request;
    let _ = render(&mut app, vec![]);
    app.backend.emit_for_test(Event::Request(request, Ok(json!(TaskHistoryPage {
        entries: vec![TaskHistoryEntry {
            sequence: 1, created_unix_ms: 1, message: "Integration blockiert: test.rs".into(),
             level: TaskHistoryLevel::Error, command_id: Some(merger), factory_order: None, log: None, command_state: None,
        }],
        next_before: None,
    }))));
    app.receive();
    let text = render(&mut app, vec![]);
    assert!(text.iter().any(|s| s.contains("test.rs")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains(PUBLICATION_BLOCKED_PREFIX)
        || s.contains("Änderungen liegen im Worktree, nicht im Zielbranch.")), "{text:?}");
}

#[test]
fn copying_transcript_text_and_escape_outside_the_composer_leave_the_running_chat_alone() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].state = CommandState::Accepted;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    snapshot.server_capabilities.push(SESSION_CHAT_CAPABILITY.into());
    let root = snapshot.commands[0].id;
    snapshot.manual_sessions.push(root);
    app.open_session(app.settings.project.unwrap(), root);
    let response = "Copy this response";
    app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"reply","type":"assistant","text":response}),
    })]);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let mut time = 0.0;
    let mut draw = |app: &mut App, events| {
        time += 0.1;
        ctx.run(egui::RawInput { time: Some(time), events,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.update(ctx))
    };
    draw(&mut app, vec![]);
    app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Retain my draft".into();
    let output = draw(&mut app, vec![]);
    let rect = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == response =>
            Some(text.galley.rect.translate(text.pos.to_vec2())),
        _ => None,
    }).expect("visible response");
    let start = rect.left_center() + egui::vec2(1.0, 0.0);
    let end = rect.right_center();
    let press = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    draw(&mut app, vec![egui::Event::PointerMoved(start), press(start, true)]);
    draw(&mut app, vec![egui::Event::PointerMoved(end)]);
    draw(&mut app, vec![press(end, false)]);
    let output = draw(&mut app, vec![egui::Event::Key {
        key: egui::Key::C, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL,
    }, egui::Event::Copy]);
    assert!(output.platform_output.commands.iter().any(|command| matches!(command,
        egui::OutputCommand::CopyText(text) if text.contains("this response"))));
    for _ in 0..2 {
        draw(&mut app, crate::native::enter_key_events(
            sdl3::keyboard::Keycode::Escape, sdl3::keyboard::Mod::NOMOD, false));
    }
    assert!(app.settings.pending.is_empty());
    assert!(!crate::session_interrupt::hint(&ctx));
    assert_eq!(app.session_prompts[&root].draft.prompt, "Retain my draft");
}

#[test]
fn opencode_selects_past_both_viewport_edges_without_drag_scrolling_inside() {
    let press = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    for sign in [-1.0, 1.0] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        let root = snapshot.commands[0].id;
        app.open_session(app.settings.project.unwrap(), root);
        app.tabs[0].follow = false;
        app.tabs[0].scroll_to_end = false;
        let marker = |n| format!("Selection-line-{n:03}");
        app.tabs[0].archives.insert(root, (1..=140).map(|n| Arc::new(ArchivedMessage {
            sequence: n, sample_revision: 1, captured_unix_ms: n,
            message: json!({"id":format!("message-{n}"),"type":"assistant","text":marker(n)}),
        })).collect());
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let mut time = 0.0;
        let mut render = |app: &mut App, events| {
            time += 1.0 / 60.0;
            ctx.run(egui::RawInput {
                time: Some(time), events,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 550.0))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx))
        };
        render(&mut app, vec![]);
        let (id, pane) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let scroll = || egui::scroll_area::State::load(&ctx, id).unwrap();
        let mut state = scroll();
        state.offset.y = 1850.0;
        state.store(&ctx, id);
        let output = render(&mut app, vec![]);
        let (_, start, line) = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                let line: u64 = text.galley.text().strip_prefix("Selection-line-")?.parse().ok()?;
                let pos = text.galley.rect.translate(text.pos.to_vec2()).center();
                pane.contains(pos).then_some(((pos.y - pane.center().y).abs(), pos, line))
            }
            _ => None,
        }).min_by(|a, b| a.0.total_cmp(&b.0)).expect("visible selectable label");
        let inside = start + egui::vec2(0.0, sign * 30.0);
        render(&mut app, vec![egui::Event::PointerMoved(start)]);
        let original = scroll().offset.y;
        render(&mut app, vec![press(start, true)]);
        render(&mut app, vec![egui::Event::PointerMoved(inside)]);
        assert_eq!(scroll().offset.y, original, "selecting inside must not pan the viewport");
        let edge = if sign < 0.0 { pane.top() } else { pane.bottom() };
        let outside = egui::pos2(start.x, edge + sign * 60.0);
        render(&mut app, vec![egui::Event::PointerMoved(outside)]);
        for _ in 0..95 { render(&mut app, vec![]); }
        assert!((scroll().offset.y - original) * sign > pane.height(), "continuous edge scroll ({sign})");
        render(&mut app, vec![press(outside, false)]);
        let stopped = scroll().offset.y;
        let output = render(&mut app, vec![egui::Event::Copy]);
        assert_eq!(scroll().offset.y, stopped, "auto-scroll must stop on release");
        let copied = output.platform_output.commands.iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.as_str()),
            _ => None,
        }).expect("selection is still copyable after the anchor has scrolled out of view");
        for distance in [1, 16] {
            let expected = marker((line as i64 + sign as i64 * distance) as u64);
            assert!(copied.contains(&expected), "missing {expected} for {sign}: {copied:?}");
        }
    }
}

#[test]
fn opencode_tool_calls_open_details_from_the_expanded_transcript() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    app.open_session(app.settings.project.unwrap(), root);
    app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"tools","type":"assistant","content":(1..=30).map(|i| json!({
            "type":"tool","callId":format!("call-{i}"),"name":"bash","state":{"status":"completed",
                "input":{"command":format!("command-{i}")},"output":format!("detailed output {i}")}
        })).collect::<Vec<_>>()}),
    })]);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        events,
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let text_rect = |output: &egui::FullOutput, suffix: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text().ends_with(suffix) =>
            Some(text.galley.rect.translate(text.pos.to_vec2())),
        _ => None,
    });
    render(&mut app, vec![]);
    let collapsed = render(&mut app, vec![]);
    let header = text_rect(&collapsed, "+ 30 Befehle").expect("collapsed group").center();
    render(&mut app, click_events(header));
    render(&mut app, vec![]);
    let expanded = render(&mut app, vec![]);
    let call = text_rect(&expanded, "bash command-30").expect("last tool row").center();
    let press = |pressed| egui::Event::PointerButton {
        pos: call, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    render(&mut app, vec![egui::Event::PointerMoved(call)]);
    render(&mut app, vec![press(true)]);
    render(&mut app, vec![press(false)]);
    let details = render(&mut app, vec![]);
    assert!(text_rect(&details, "detailed output 30").is_some(), "click must open the selected call's detail dialog");
}

#[test]
fn opening_opencode_activity_reveals_its_end_without_jumping_to_the_latest_message() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    app.open_session(app.settings.project.unwrap(), root);
    app.tabs[0].archives.insert(root, [
        json!({"id":"tool","type":"assistant","content":(1..=30).map(|i| json!({
            "type":"tool","name":"bash","state":{"status":"completed","input":{"command":format!("check-{i}")},
            "output":format!("{}End of tool output {i}", "Tool output line\n".repeat(15))},
        })).collect::<Vec<_>>()}),
        json!({"id":"later","type":"assistant","text":format!("{}Newest message", "Later text.\n\n".repeat(6))}),
    ].into_iter().enumerate().map(|(i, message)| Arc::new(ArchivedMessage {
        sequence: i as u64 + 1, sample_revision: 1, captured_unix_ms: i as u64, message,
    })).collect());
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let mut time = 0.0;
    let mut render = |app: &mut App, events| {
        time += 1.0 / 60.0;
        ctx.run(egui::RawInput {
            time: Some(time), events,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 620.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx))
    };
    let text_rect = |output: &egui::FullOutput, suffix: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text().ends_with(suffix) => Some(text.galley.rect.translate(text.pos.to_vec2())),
        _ => None,
    });
    render(&mut app, vec![]);
    let collapsed = render(&mut app, vec![]);
    let click = text_rect(&collapsed, "+ 30 Befehle").expect("collapsed activity group").center();
    let press = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    render(&mut app, vec![egui::Event::PointerMoved(click)]);
    render(&mut app, vec![press(click, true)]);
    render(&mut app, vec![press(click, false)]);
    render(&mut app, vec![]);
    let expanded = render(&mut app, vec![]);
    let (_, pane) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
    let end = text_rect(&expanded, "bash check-30").expect("last compact call").bottom();
    assert!(end <= pane.bottom() && end >= pane.bottom() - 40.0, "tool end at {end}, viewport {pane:?}");
    assert!(text_rect(&expanded, "Newest message").is_none_or(|rect| rect.top() >= pane.bottom()));
    assert!(!app.tabs[0].follow);
}
