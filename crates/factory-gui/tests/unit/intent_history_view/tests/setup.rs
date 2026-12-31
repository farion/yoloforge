use super::*;
use serde_json::json;
use std::time::{Duration, Instant};
fn setup() -> (App, TicketId, CommandId) {
    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities.extend([
        factory_protocol::intent_history::CAPABILITY.into(),
        factory_protocol::SESSION_PROMPT_DELIVERY_CAPABILITY.into(),
    ]);
    s.questions.clear();
    s.tickets[0].prompt = Some("Auftrag".into());
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let ticket = s.tickets[0].clone();
    let command = s.commands[0].clone();
    app.view_intent(ticket.id);
    app.indexed_contexts.insert(ticket.id);
    let tab = &mut app.tabs[0];
    tab.intent_history
        .commands
        .insert(command.id, command.clone());
    tab.intent_history.facts_current = true;
    tab.intent_history.payload.value = Some(ticket.clone());
    tab.intent_history.inputs_loaded = true;
    tab.intent_history.events_loaded = true;
    // Interaction tests start with an already published document. Bootstrap
    // tests below explicitly reset publication and complete their own readers.
    tab.intent_history.presented = true;
    tab.awaiting_session = false;
    tab.initialized.insert(command.id);
    tab.archives.insert(command.id, vec![]);
    (app, ticket.id, command.id)
}
fn draw(app: &mut App, events: Vec<egui::Event>) -> Vec<String> {
    let output = crate::tests::shell_frame(app, egui::vec2(1360., 900.), events);
    crate::tests::frame_text(&output)
}
fn message(id: &str, sequence: u64, text: &str) -> Arc<ArchivedMessage> {
    Arc::new(ArchivedMessage {
        sequence,
        sample_revision: 1,
        captured_unix_ms: sequence,
        message: json!({"id":id,"type":"assistant","text":text,"time":{"created":1000-sequence.min(999)}}),
    })
}

fn native(command: CommandId, id: &str, time: u64) -> conversation::TranscriptRow {
    let mut m = message(id, time, id);
    Arc::make_mut(&mut m).message["time"]["created"] = json!(time);
    conversation::TranscriptRow::Message(command, m)
}
fn event(sequence: u64, time: u64, command: CommandId) -> Row {
    Row::Event(TaskHistoryEntry {
        sequence,
        created_unix_ms: time,
        message: sequence.to_string(),
        level: factory_protocol::TaskHistoryLevel::Info,
        log: None,
        command_id: Some(command),
        factory_order: None,
        command_state: None,
    })
}
fn labels(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            Row::Native(conversation::TranscriptRow::Message(_, m)) => {
                m.message["id"].as_str().unwrap().into()
            }
            Row::Section(c, _) => format!("section/{}", c.id),
            Row::Event(e) => format!("event/{}", e.sequence),
            Row::Input(_, true) => "input".into(),
            Row::Input(_, false) => "receipt".into(),
            Row::Result(_, _, _) => "result".into(),
            _ => "other".into(),
        })
        .collect()
}

#[test]
fn causal_facts_split_executions_not_their_authoritative_native_order() {
    let (app, _, root) = setup();
    let first = app.tabs[0].intent_history.commands[&root].clone();
    let mut second = first.clone();
    second.id = CommandId::new();
    let native = vec![
        native(root, "a", 100),
        native(root, "b", 300),
        native(second.id, "c", 200),
        native(second.id, "d", 500),
    ];
    let rows = merge_rows(
        native,
        vec![
            Row::Section(first, 1),
            Row::Section(second.clone(), 2),
            event(10, 250, root),
            event(2, 250, root),
        ],
    );
    assert_eq!(
        labels(&rows),
        vec![
            format!("section/{root}"),
            "a".into(),
            "event/2".into(),
            "event/10".into(),
            "b".into(),
            format!("section/{}", second.id),
            "c".into(),
            "d".into()
        ]
    );
}

#[test]
fn order_and_settings_precede_native_history_without_reordering_it() {
    let (app, _, root) = setup();
    let ticket = app.tabs[0].intent_history.payload.value.as_ref().unwrap();
    for native in [
        vec![],
        vec![native(root, "first", 300), native(root, "second", 100)],
    ] {
        let rows = merge_rows(
            native,
            vec![Row::Order(ticket.clone()), Row::Settings(ticket.clone())],
        );
        assert!(matches!(&rows[0], Row::Order(_)));
        assert!(matches!(&rows[1], Row::Settings(_)));
        assert_eq!(
            labels(&rows[2..]),
            if rows.len() == 2 {
                vec![]
            } else {
                vec!["first", "second"]
            }
        );
    }
}

#[test]
fn accepted_input_is_replaced_in_the_same_gap_and_keeps_its_anchor() {
    let (_, _, root) = setup();
    let input = Input {
        sequence: 1,
        request_id: RequestId::new(),
        command_id: Some(root),
        accepted_unix_ms: 150,
        delivered_unix_ms: Some(200),
        processed_unix_ms: None,
        prompt: "followup".into(),
        attachments: vec![],
        images: vec![],
    };
    let request_id = factory_protocol::queued_prompt_message_id(input.request_id);
    let pending = merge_rows(
        vec![native(root, "before", 100), native(root, "answer", 300)],
        vec![Row::Input(input.clone(), true)],
    );
    let archived = merge_rows(
        vec![
            native(root, "before", 100),
            native(root, &request_id, 200),
            native(root, "answer", 300),
        ],
        vec![Row::Input(input.clone(), false)],
    );
    assert_eq!(labels(&pending), ["before", "input", "answer"]);
    assert_eq!(
        labels(&archived),
        ["before", request_id.as_str(), "receipt", "answer"]
    );
    assert_eq!(pending[1].key(), archived[1].key());
    assert_ne!(archived[1].key(), archived[2].key());
}

#[test]
fn native_parent_identity_anchors_an_input_even_when_the_answer_clock_is_older() {
    let (_, _, root) = setup();
    let input = Input {
        sequence: 1,
        request_id: RequestId::new(),
        command_id: Some(root),
        accepted_unix_ms: 200,
        delivered_unix_ms: None,
        processed_unix_ms: None,
        prompt: "followup".into(),
        attachments: vec![],
        images: vec![],
    };
    let conversation::TranscriptRow::Message(_, mut answer) = native(root, "answer", 100) else {
        unreachable!()
    };
    Arc::make_mut(&mut answer).message["parentID"] =
        json!(factory_protocol::queued_prompt_message_id(input.request_id));
    let rows = merge_rows(
        vec![
            native(root, "before", 50),
            conversation::TranscriptRow::Message(root, answer),
        ],
        vec![Row::Input(input, true)],
    );
    assert_eq!(labels(&rows), ["before", "input", "answer"]);
}

#[test]
fn an_archive_arriving_before_the_input_receipt_already_replaces_the_pending_prompt() {
    let (mut app, intent, root) = setup();
    let request = RequestId::new();
    app.write("input","POST",format!("/v1/tasks/{intent}/inputs"),
        json!({"request_id":request,"prompt":"Unique followup","images":[],"files":[],"delivery":"steer"}));
    let mut archived = message(&factory_protocol::queued_prompt_message_id(request), 1, "");
    Arc::make_mut(&mut archived).message = json!({"id":factory_protocol::queued_prompt_message_id(request),
        "type":"user","text":"Unique followup"});
    app.tabs[0].archives.get_mut(&root).unwrap().push(archived);
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let text = draw(&mut app, vec![]);
    assert_eq!(
        text.iter()
            .filter(|text| text.as_str() == "Unique followup")
            .count(),
        1,
        "{text:?}"
    );
    let keys = &app.tabs[0].intent_history.layout;
    assert_eq!(
        keys.len(),
        keys.iter().collect::<std::collections::HashSet<_>>().len()
    );
}

#[test]
fn shared_projection_groups_tools_and_keeps_the_handoff_after_the_answer() {
    let (mut app, _, root) = setup();
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = root;
    question.external.kind = QuestionKind::Permission;
    question.external.payload = json!({"action":"factory_handoff",
        "source":{"type":"tool","id":"handoff-call","messageID":"handoff-message"}});
    question.state = QuestionState::Answered;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions = vec![question];
    let mut tool = message("handoff-message", 1, "");
    Arc::make_mut(&mut tool).message = json!({"id":"handoff-message","type":"assistant","content":[
        {"type":"tool","id":"read-call","name":"read","state":{"status":"completed","input":{"path":"README.md"},"output":"read output"}},
        {"type":"tool","id":"handoff-call","name":"factory_handoff","state":{"status":"completed","input":{},"output":"Requested"}}]});
    let snapshot = app.snapshot.as_deref().unwrap();
    let sources = std::collections::BTreeSet::from([root]);
    let native = conversation::transcript_rows_for_sources(
        vec![(root, tool), (root, message("final", 2, "Final answer"))],
        Some(snapshot),
        root,
        None,
        &BTreeMap::new(),
        Some(&sources),
    );
    assert!(matches!(
        native.as_slice(),
        [
            conversation::TranscriptRow::Message(..),
            conversation::TranscriptRow::Message(..),
            conversation::TranscriptRow::Question(_)
        ]
    ));
    let rows = merge_rows(native, vec![]);
    let span = rows
        .iter()
        .filter_map(|row| {
            if let Row::Native(row) = row {
                Some(row.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let projected = document_rows(&rows, &span, snapshot);
    assert!(
        matches!(&projected[0],DocumentRow::Native(conversation::DisplayRow::Activity(items)) if items.len()==2)
    );
    assert!(matches!(
        projected.last(),
        Some(DocumentRow::Native(conversation::DisplayRow::Original(
            conversation::TranscriptRow::Question(_)
        )))
    ));
}

#[test]
fn deterministic_result_follows_its_completion_event_not_its_dispatch_clock() {
    let (_, _, root) = setup();
    let rows = merge_rows(
        vec![native(root, "before", 100), native(root, "after", 400)],
        vec![
            event(1, 300, root),
            Row::Result(
                CommandId::new(),
                CommandOutput::TargetGit {
                    git_summary: "done".into(),
                    git_succeeded: true,
                },
                300,
            ),
        ],
    );
    assert_eq!(labels(&rows), ["before", "event/1", "result", "after"]);
}

#[test]
fn visible_intent_composer_receives_clipboard_across_phase_changes() {
    let (mut app, intent, _) = setup();
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let stable = CommandId(intent.0);
    let target = app.session_prompts[&stable].id;
    assert_eq!(app.clipboard_image_target(), Some(target));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Validating;
    draw(&mut app, vec![]);
    assert_eq!(app.clipboard_image_target(), None);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::InProgress;
    draw(&mut app, vec![]);
    assert_eq!(app.clipboard_image_target(), Some(target));
    app.active_tab = 0;
    assert_eq!(app.clipboard_image_target(), None);
}

#[test]
fn a_visible_question_composer_uses_its_current_execution_root_for_native_images() {
    let (mut app, _, root) = setup();
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    let mut command = app.tabs[0].intent_history.commands[&root].clone();
    command.id = CommandId::new();
    question.command_id = command.id;
    app.tabs[0]
        .intent_history
        .commands
        .insert(command.id, command.clone());
    app.question_attachment_target = Some((command.session_root(), question.id));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions = vec![question.clone()];
    assert!(
        matches!(app.native_attachment_target(),Some(crate::backend::AttachmentTarget::Question(id)) if id==question.id)
    );
    app.question_attachment_target = Some((root, question.id));
    assert!(
        app.native_attachment_target().is_none(),
        "a previous phase is not the visible question composer"
    );
}

#[test]
fn navigation_actions_are_beside_the_header_status_not_above_the_history() {
    let (mut app, _, _) = setup();
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let ctx = app.backend.context();
    let rect = |name| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
            .unwrap()
    };
    let pill = rect("test-intent-title-pill");
    let jump = rect("test-intent-jump-menu");
    assert!(jump.left() >= pill.right());
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-current-step")))
        .is_none());
    assert!((jump.center().y - pill.center().y).abs() < 4.);
}

#[test]
fn footer_uses_the_current_execution_model_runner_and_native_completion() {
    for variant in [None, Some("high")] {
        let (mut app, _, root) = setup();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut next = s.commands[0].clone();
        next.id = CommandId::new();
        let profile = &mut next.agent_spec.as_mut().unwrap().profile;
        profile.model_id = "Current-model".into();
        profile.provider_id = "Current-provider".into();
        profile.reasoning_variant = variant.map(str::to_owned);
        // Execution labels include reasoning between model and provider on all clients.
        let expected = format!(
            "Current-model / {} / Current-provider · Test-Runner",
            variant.unwrap_or(crate::tr!("Modellstandard"))
        );
        s.commands.push(next.clone());
        s.tickets[0].execution_command = Some(next.id);
        app.tabs[0].phase_commands.insert(next.id, next.clone());
        app.tabs[0].initialized.insert(next.id);
        app.tabs[0].archives.insert(next.id, vec![]);
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let text = draw(&mut app, vec![]);
        assert!(text.iter().any(|t| t.contains(&expected)), "{text:?}");
        let active = || {
            app.backend
                .context()
                .data(|d| d.get_temp::<bool>(egui::Id::new("test-intent-footer-active")))
                .unwrap()
        };
        assert!(
            active(),
            "the current execution, not the original session {root}, is running"
        );
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .commands
            .retain(|command| command.id != next.id);
        draw(&mut app, vec![]);
        assert!(
            app.backend
                .context()
                .data(|d| d.get_temp::<bool>(egui::Id::new("test-intent-footer-active")))
                .unwrap(),
            "a compact snapshot does not discard the loaded current execution context"
        );
        let mut ended = message("idle", 5, "");
        Arc::make_mut(&mut ended).message =
            json!({"id":"idle","type":"idle","outcome":"succeeded"});
        app.tabs[0].archives.get_mut(&next.id).unwrap().push(ended);
        let text = draw(&mut app, vec![]);
        assert!(
            text.iter()
                .any(|t| t.starts_with(crate::tr!("Abgeschlossen")) && t.contains(&expected)),
            "{text:?}"
        );
        assert!(!app
            .backend
            .context()
            .data(|d| d.get_temp::<bool>(egui::Id::new("test-intent-footer-active")))
            .unwrap());
        app.tabs[0].selected_execution = Some(root);
        let intent = app.tabs[0].intent.unwrap();
        app.write("input","POST",format!("/v1/tasks/{intent}/inputs"),
            json!({"request_id":RequestId::new(),"prompt":"Followup","images":[],"files":[],"delivery":"steer"}));
        draw(&mut app, vec![]);
        assert!(app.backend.context().data(|d|d.get_temp::<bool>(egui::Id::new("test-intent-footer-active"))).unwrap(),
            "submission starts the dots immediately, independently of a historical section selection");
    }
}

#[test]
fn compact_header_keeps_navigation_before_acceptance_in_both_languages() {
    for language in [
        crate::i18n::Language::German,
        crate::i18n::Language::English,
    ] {
        crate::i18n::set_language(language);
        for width in [320., 550., 1000.] {
            let ctx = egui::Context::default();
            crate::app::configure_style(&ctx);
            let _ = ctx.run(
                crate::tests::frame_input(egui::vec2(width, 180.), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let ([more, jump], accept) = design::intent_history_content_header(
                            ui,
                            "Long Intent title that must elide",
                            [
                                (
                                    egui_phosphor::regular::DOTS_THREE,
                                    crate::tr!("Statistik"),
                                    None,
                                ),
                                (
                                    egui_phosphor::regular::LIST,
                                    crate::tr!("Zu Abschnitt springen"),
                                    None,
                                ),
                            ],
                            Some((crate::tr!("Warten auf Abnahme"), crate::app::PURPLE)),
                            Some((
                                egui_phosphor::regular::CHECK,
                                crate::tr!("Abgeschlossen"),
                                None,
                            )),
                            Default::default(),
                        );
                        let pill = ui
                            .data(|d| {
                                d.get_temp::<egui::Rect>(egui::Id::new("test-intent-title-pill"))
                            })
                            .unwrap();
                        let accept = accept.unwrap();
                        assert!(pill.right() <= jump.rect.left());
                        assert!(jump.rect.right() <= accept.rect.left());
                        assert!(accept.rect.right() <= more.rect.left());
                        assert!(more.rect.right() <= width);
                        assert!((pill.center().y - jump.rect.center().y).abs() < 4.);
                    });
                },
            );
        }
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn unified_tool_click_opens_details_and_keeps_live_output() {
    let (mut app, _, command) = setup();
    let tool = |revision, output| {
        Arc::new(ArchivedMessage {
            sequence: revision,
            sample_revision: revision,
            captured_unix_ms: revision,
            message: json!({"id":"tool-message","type":"assistant","content":[{
            "type":"tool","callId":"call","name":"shell","state":{"status":"running",
                "input":{"command":"inspect-file"},"output":output}}]}),
        })
    };
    app.tabs[0]
        .archives
        .insert(command, vec![tool(1, "initial tool detail")]);
    draw(&mut app, vec![]);
    draw(&mut app, vec![]);
    let mut group = None;
    crate::tests::shell_frame(&mut app, egui::vec2(1360., 900.), vec![])
        .shapes
        .iter()
        .for_each(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                if t.galley.text() == format!("+ {}", crate::tr!("1 Befehl")) {
                    group = Some(t.pos + t.galley.size() * 0.5);
                }
            }
        });
    draw(
        &mut app,
        crate::tests::click_events(group.expect("collapsed tool group")),
    );
    draw(&mut app, vec![]);
    let mut point = None;
    crate::tests::shell_frame(&mut app, egui::vec2(1360., 900.), vec![])
        .shapes
        .iter()
        .for_each(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                if t.galley.text().ends_with("shell inspect-file") {
                    point = Some(t.pos + t.galley.size() * 0.5);
                }
            }
        });
    draw(
        &mut app,
        crate::tests::click_events(point.expect("tool call")),
    );
    assert!(draw(&mut app, vec![])
        .iter()
        .any(|t| t.contains("initial tool detail")));
    app.tabs[0]
        .archives
        .insert(command, vec![tool(2, "updated tool detail")]);
    let text = draw(&mut app, vec![]);
    assert!(text.iter().any(|t| t.contains("updated tool detail")));
    assert!(!text.iter().any(|t| t.contains("initial tool detail")));
}

#[test]
fn unified_saved_native_form_loads_selects_and_submits_through_the_answer_composer() {
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    let (mut app, _, command) = setup();
    question.command_id = command;
    question.session_id = agent_session_id(command);
    question.external.payload = json!({"title":"Questions","metadata":{"kind":"question"},"fields":[{
        "key":"q0","title":"Choose implementation","description":"Which approach?","type":"string","required":true,
        "options":[{"value":"safe","label":"Use the safe approach"}]
    }]});
    let full = question.clone();
    question.external.payload = json!({"_factory_metadata_only":true,"title":"Questions"});
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions = vec![question];
    app.tabs[0].archives.insert(command,vec![Arc::new(ArchivedMessage {
        sequence:1,sample_revision:1,captured_unix_ms:1,
        message:json!({"id":"native-question","type":"assistant","content":[{
            "type":"tool","callId":"question-call","name":"question","state":{"status":"running","input":{
                "questions":[{"header":"Choose implementation","question":"Which approach?",
                    "options":[{"label":"Use the safe approach"}]}]}}}]}),
    })]);
    draw(&mut app, vec![]);
    assert!(app.tabs[0].question_details_loading.contains(&full.id));
    app.backend
        .emit_for_test(crate::backend::Event::SessionQuestions(
            app.tabs[0].root,
            vec![full.id],
            Ok(vec![full.clone()]),
        ));
    app.receive();
    let ctx = app.backend.context().clone();
    let rect = |id| {
        ctx.data(|d| d.get_temp::<egui::Rect>(id))
            .expect("answer control must be rendered")
    };
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let option = rect(egui::Id::new((
        "test-question-option",
        "Use the safe approach",
    )));
    draw(
        &mut app,
        crate::tests::click_events(option.left_center() + egui::vec2(6., 0.)),
    );
    assert_eq!(app.settings.question_drafts[0].values["q0"], "safe");
    draw(&mut app, vec![]);
    let submit = rect(egui::Id::new(("test-session-prompt-submit", command)));
    draw(&mut app, crate::tests::click_events(submit.center()));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(
        app.settings.pending[0].path,
        format!("/v1/questions/{}/answer", full.id)
    );
    assert_eq!(app.settings.pending[0].body["answer"], json!({"q0":"safe"}));
    draw(&mut app, crate::tests::click_events(submit.center()));
    assert_eq!(
        app.settings.pending.len(),
        1,
        "a pending answer must not be sent twice"
    );
}

#[test]
fn unified_generic_form_uses_one_inline_submit_and_queued_answers_do_not_block_the_next_question() {
    let mut template = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    let (mut app, _, command) = setup();
    // Both questions belong to this execution, not the independently created fixture session.
    template.session_id = app.tabs[0].intent_history.commands[&command].session_id();
    let mut queued = template.clone();
    queued.command_id = command;
    queued.state = QuestionState::AnswerQueued;
    queued.external.payload = json!({"fields":[{"key":"q0","title":"Previous choice","type":"string",
        "options":[{"value":"old","label":"Previous option"}]}]});
    let mut generic = template;
    generic.id = QuestionId::new();
    generic.command_id = command;
    generic.external.payload = json!({"fields":[{
        "key":"confirmed","title":"Confirm saved form","type":"boolean","required":true,"default":true
    }]});
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions = vec![queued, generic.clone()];
    let ctx = app.backend.context().clone();
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let submit = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-inline-question-submit", generic.id)))
        })
        .expect("generic forms need an inline answer action");
    let text = draw(&mut app, vec![]);
    assert_eq!(
        text.iter()
            .filter(|text| text.as_str() == "Confirm saved form *")
            .count(),
        1,
        "the archived question must not create a second form: {text:?}"
    );
    draw(&mut app, crate::tests::click_events(submit.center()));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(
        app.settings.pending[0].path,
        format!("/v1/questions/{}/answer", generic.id)
    );
    assert_eq!(
        app.settings.pending[0].body["answer"],
        json!({"confirmed":true})
    );
}

#[test]
fn supplements_render_images_and_quiet_right_aligned_receipts_without_dates() {
    let (mut app, _, _) = setup();
    let image = PromptImage {
        name: "clipboard.png".into(),
        mime: "image/png".into(),
        data: "aW1hZ2U=".into(),
    };
    let input:Input=serde_json::from_value(json!({"sequence":1,"request_id":RequestId::new(),
        "command_id":null,"accepted_unix_ms":1798067298000u64,"delivered_unix_ms":null,
        "processed_unix_ms":null,"prompt":"More candidates","images":[image],"attachments":["notes.txt"]})).unwrap();
    let key = format!(
        "submitted/{:016x}",
        egui::Id::new(("intent-input", input.request_id))
            .with(0usize)
            .value()
    );
    let ctx = app.backend.context().clone();
    let texture = ctx.load_texture(
        "intent-image",
        egui::ColorImage::filled([80, 60], crate::app::BLUE),
        Default::default(),
    );
    app.previews.insert(key.clone(), Some(Ok(texture)));
    let mut right = 0.;
    let output = ctx.run(
        crate::tests::frame_input(egui::vec2(800., 600.), vec![]),
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                right = ui.max_rect().right();
                Row::Input(input.clone(), true).show(ui, &mut app, 0);
            });
        },
    );
    let text = crate::tests::frame_text(&output);
    assert!(text.iter().any(|t| t == "More candidates"));
    assert!(text.iter().any(|t| t == "Anhang: notes.txt"));
    assert!(!text
        .iter()
        .any(|t| t.contains("clipboard.png") || t.contains("2026")));
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-image-surface", &key))))
        .is_some());
    let receipt = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == crate::tr!("Vorgemerkt") => Some(t),
            _ => None,
        })
        .unwrap();
    assert!((receipt.pos.x + receipt.galley.rect.right() - right).abs() < 2.);
    assert!(receipt
        .galley
        .job
        .sections
        .iter()
        .all(|s| s.format.color == MUTED));
}
