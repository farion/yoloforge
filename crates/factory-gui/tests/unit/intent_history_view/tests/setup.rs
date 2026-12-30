use super::*;
use serde_json::json;
use std::time::{Duration, Instant};
fn setup()->(App,TicketId,CommandId) {
    let mut app=crate::tests::fixture();
    let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities.extend([factory_protocol::intent_history::CAPABILITY.into(),factory_protocol::SESSION_PROMPT_DELIVERY_CAPABILITY.into()]);
    s.questions.clear();
    s.tickets[0].prompt=Some("Auftrag".into());
    s.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Running;
    let ticket=s.tickets[0].clone();
    let command=s.commands[0].clone();
    app.view_intent(ticket.id);
    app.indexed_contexts.insert(ticket.id);
    let tab=&mut app.tabs[0];
    tab.intent_history.commands.insert(command.id,command.clone());
    tab.intent_history.facts_current=true;
    tab.intent_history.payload.value=Some(ticket.clone());
    tab.intent_history.inputs_loaded=true;
    tab.intent_history.events_loaded=true;
    // Interaction tests start with an already published document. Bootstrap
    // tests below explicitly reset publication and complete their own readers.
    tab.intent_history.presented=true;
    tab.awaiting_session=false;
    tab.initialized.insert(command.id);
    tab.archives.insert(command.id,vec![]);
    (app,ticket.id,command.id)
}
fn draw(app:&mut App,events:Vec<egui::Event>)->Vec<String> {
    let ctx=app.backend.context().clone();
    let output=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),events,..Default::default()},|ctx|app.draw_shell(ctx));
    let mut text=vec![];
    for shape in output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
    text
}
fn message(id:&str,sequence:u64,text:&str)->Arc<ArchivedMessage> {
    Arc::new(ArchivedMessage {sequence,sample_revision:1,captured_unix_ms:sequence,
        message:json!({"id":id,"type":"assistant","text":text,"time":{"created":1000-sequence.min(999)}})})
}

fn native(command:CommandId,id:&str,time:u64)->conversation::TranscriptRow {
    let mut m=message(id,time,id);
    Arc::make_mut(&mut m).message["time"]["created"]=json!(time);
    conversation::TranscriptRow::Message(command,m)
}
fn event(sequence:u64,time:u64,command:CommandId)->Row {
    Row::Event(TaskHistoryEntry {sequence,created_unix_ms:time,message:sequence.to_string(),
        level:factory_protocol::TaskHistoryLevel::Info,log:None,command_id:Some(command),factory_order:None,command_state:None})
}
fn labels(rows:&[Row])->Vec<String> {rows.iter().map(|row|match row {
    Row::Native(conversation::TranscriptRow::Message(_,m))=>m.message["id"].as_str().unwrap().into(),
    Row::Section(c,_)=>format!("section/{}",c.id),
    Row::Event(e)=>format!("event/{}",e.sequence),
    Row::Input(_,true)=>"input".into(),Row::Input(_,false)=>"receipt".into(),
    Row::Result(_,_,_)=>"result".into(),_=>"other".into(),
}).collect()}

#[test]
fn causal_facts_split_executions_not_their_authoritative_native_order() {
    let (app,_,root)=setup();
    let first=app.tabs[0].intent_history.commands[&root].clone();
    let mut second=first.clone();second.id=CommandId::new();
    let native=vec![native(root,"a",100),native(root,"b",300),
        native(second.id,"c",200),native(second.id,"d",500)];
    let rows=merge_rows(native,vec![Row::Section(first,1),Row::Section(second.clone(),2),
        event(10,250,root),event(2,250,root)]);
    assert_eq!(labels(&rows),vec![format!("section/{root}"),"a".into(),"event/2".into(),"event/10".into(),
        "b".into(),format!("section/{}",second.id),"c".into(),"d".into()]);
}

#[test]
fn order_and_settings_precede_native_history_without_reordering_it() {
    let (app,_,root)=setup();
    let ticket=app.tabs[0].intent_history.payload.value.as_ref().unwrap();
    for native in [vec![],vec![native(root,"first",300),native(root,"second",100)]] {
        let rows=merge_rows(native,vec![Row::Order(ticket.clone()),Row::Settings(ticket.clone())]);
        assert!(matches!(&rows[0],Row::Order(_)));
        assert!(matches!(&rows[1],Row::Settings(_)));
        assert_eq!(labels(&rows[2..]),if rows.len()==2 {vec![]} else {vec!["first","second"]});
    }
}

#[test]
fn accepted_input_is_replaced_in_the_same_gap_and_keeps_its_anchor() {
    let (_,_,root)=setup();
    let input=Input {sequence:1,request_id:RequestId::new(),command_id:Some(root),accepted_unix_ms:150,
        delivered_unix_ms:Some(200),processed_unix_ms:None,prompt:"followup".into(),attachments:vec![],images:vec![]};
    let request_id=factory_protocol::queued_prompt_message_id(input.request_id);
    let pending=merge_rows(vec![native(root,"before",100),native(root,"answer",300)],vec![Row::Input(input.clone(),true)]);
    let archived=merge_rows(vec![native(root,"before",100),native(root,&request_id,200),native(root,"answer",300)],
        vec![Row::Input(input.clone(),false)]);
    assert_eq!(labels(&pending),["before","input","answer"]);
    assert_eq!(labels(&archived),["before",request_id.as_str(),"receipt","answer"]);
    assert_eq!(pending[1].key(),archived[1].key());
    assert_ne!(archived[1].key(),archived[2].key());
}

#[test]
fn native_parent_identity_anchors_an_input_even_when_the_answer_clock_is_older() {
    let (_,_,root)=setup();
    let input=Input {sequence:1,request_id:RequestId::new(),command_id:Some(root),accepted_unix_ms:200,
        delivered_unix_ms:None,processed_unix_ms:None,prompt:"followup".into(),attachments:vec![],images:vec![]};
    let conversation::TranscriptRow::Message(_,mut answer)=native(root,"answer",100) else {unreachable!()};
    Arc::make_mut(&mut answer).message["parentID"]=json!(factory_protocol::queued_prompt_message_id(input.request_id));
    let rows=merge_rows(vec![native(root,"before",50),conversation::TranscriptRow::Message(root,answer)],vec![Row::Input(input,true)]);
    assert_eq!(labels(&rows),["before","input","answer"]);
}

#[test]
fn an_archive_arriving_before_the_input_receipt_already_replaces_the_pending_prompt() {
    let (mut app,intent,root)=setup();
    let request=RequestId::new();
    app.write("input","POST",format!("/v1/tasks/{intent}/inputs"),
        json!({"request_id":request,"prompt":"Unique followup","images":[],"files":[],"delivery":"steer"}));
    let mut archived=message(&factory_protocol::queued_prompt_message_id(request),1,"");
    Arc::make_mut(&mut archived).message=json!({"id":factory_protocol::queued_prompt_message_id(request),
        "type":"user","text":"Unique followup"});
    app.tabs[0].archives.get_mut(&root).unwrap().push(archived);
    for _ in 0..3 {draw(&mut app,vec![]);}
    let text=draw(&mut app,vec![]);
    assert_eq!(text.iter().filter(|text|text.as_str()=="Unique followup").count(),1,"{text:?}");
    let keys=&app.tabs[0].intent_history.layout;
    assert_eq!(keys.len(),keys.iter().collect::<std::collections::HashSet<_>>().len());
}

#[test]
fn shared_projection_groups_tools_and_keeps_the_handoff_after_the_answer() {
    let (mut app,_,root)=setup();
    let mut question=crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id=root;
    question.external.kind=QuestionKind::Permission;
    question.external.payload=json!({"action":"factory_handoff",
        "source":{"type":"tool","id":"handoff-call","messageID":"handoff-message"}});
    question.state=QuestionState::Answered;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions=vec![question];
    let mut tool=message("handoff-message",1,"");
    Arc::make_mut(&mut tool).message=json!({"id":"handoff-message","type":"assistant","content":[
        {"type":"tool","id":"read-call","name":"read","state":{"status":"completed","input":{"path":"README.md"},"output":"read output"}},
        {"type":"tool","id":"handoff-call","name":"factory_handoff","state":{"status":"completed","input":{},"output":"Requested"}}]});
    let snapshot=app.snapshot.as_deref().unwrap();
    let sources=std::collections::BTreeSet::from([root]);
    let native=conversation::transcript_rows_for_sources(vec![(root,tool),(root,message("final",2,"Final answer"))],
        Some(snapshot),root,None,&BTreeMap::new(),Some(&sources));
    assert!(matches!(native.as_slice(),[conversation::TranscriptRow::Message(..),
        conversation::TranscriptRow::Message(..),conversation::TranscriptRow::Question(_)]));
    let rows=merge_rows(native,vec![]);
    let span=rows.iter().filter_map(|row|if let Row::Native(row)=row {Some(row.clone())}else{None}).collect::<Vec<_>>();
    let projected=document_rows(&rows,&span,snapshot);
    assert!(matches!(&projected[0],DocumentRow::Native(conversation::DisplayRow::Activity(items)) if items.len()==2));
    assert!(matches!(projected.last(),Some(DocumentRow::Native(conversation::DisplayRow::Original(conversation::TranscriptRow::Question(_))))));
}

#[test]
fn deterministic_result_follows_its_completion_event_not_its_dispatch_clock() {
    let (_,_,root)=setup();
    let rows=merge_rows(vec![native(root,"before",100),native(root,"after",400)],vec![
        event(1,300,root),Row::Result(CommandId::new(),CommandOutput::TargetGit {git_summary:"done".into(),git_succeeded:true},300)]);
    assert_eq!(labels(&rows),["before","event/1","result","after"]);
}

#[test]
fn visible_intent_composer_receives_clipboard_across_phase_changes() {
    let (mut app,intent,_)=setup();
    for _ in 0..3 {draw(&mut app,vec![]);}
    let stable=CommandId(intent.0);
    let target=app.session_prompts[&stable].id;
    assert_eq!(app.clipboard_image_target(),Some(target));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status=TicketState::Validating;
    draw(&mut app,vec![]);
    assert_eq!(app.clipboard_image_target(),None);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status=TicketState::InProgress;
    draw(&mut app,vec![]);
    assert_eq!(app.clipboard_image_target(),Some(target));
    app.active_tab=0;
    assert_eq!(app.clipboard_image_target(),None);
}

#[test]
fn a_visible_question_composer_uses_its_current_execution_root_for_native_images() {
    let (mut app,_,root)=setup();
    let mut question=crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    let mut command=app.tabs[0].intent_history.commands[&root].clone();
    command.id=CommandId::new();
    question.command_id=command.id;
    app.tabs[0].intent_history.commands.insert(command.id,command.clone());
    app.question_attachment_target=Some((command.session_root(),question.id));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions=vec![question.clone()];
    assert!(matches!(app.native_attachment_target(),Some(crate::backend::AttachmentTarget::Question(id)) if id==question.id));
    app.question_attachment_target=Some((root,question.id));
    assert!(app.native_attachment_target().is_none(),"a previous phase is not the visible question composer");
}

#[test]
fn navigation_actions_are_beside_the_header_status_not_above_the_history() {
    let (mut app,_,_)=setup();
    for _ in 0..3 {draw(&mut app,vec![]);}
    let ctx=app.backend.context();
    let rect=|name|ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
    let pill=rect("test-intent-title-pill");
    let jump=rect("test-intent-jump-menu");
    assert!(jump.left()>=pill.right());
    assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-current-step"))).is_none());
    assert!((jump.center().y-pill.center().y).abs()<4.);
}

#[test]
fn footer_uses_the_current_execution_model_runner_and_native_completion() {
    for variant in [None,Some("high")] {
        let (mut app,_,root)=setup();
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut next=s.commands[0].clone();
        next.id=CommandId::new();
        let profile=&mut next.agent_spec.as_mut().unwrap().profile;
        profile.model_id="Current-model".into();
        profile.provider_id="Current-provider".into();
        profile.reasoning_variant=variant.map(str::to_owned);
        // Execution labels include reasoning between model and provider on all clients.
        let expected=format!("Current-model / {} / Current-provider · Test-Runner",
            variant.unwrap_or(crate::tr!("Modellstandard")));
        s.commands.push(next.clone());
        s.tickets[0].execution_command=Some(next.id);
        app.tabs[0].phase_commands.insert(next.id,next.clone());
        app.tabs[0].initialized.insert(next.id);
        app.tabs[0].archives.insert(next.id,vec![]);
        for _ in 0..3 {draw(&mut app,vec![]);}
        let text=draw(&mut app,vec![]);
        assert!(text.iter().any(|t|t.contains(&expected)),"{text:?}");
        let active=||app.backend.context().data(|d|d.get_temp::<bool>(egui::Id::new("test-intent-footer-active"))).unwrap();
        assert!(active(),"the current execution, not the original session {root}, is running");
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.retain(|command|command.id!=next.id);
        draw(&mut app,vec![]);
        assert!(app.backend.context().data(|d|d.get_temp::<bool>(egui::Id::new("test-intent-footer-active"))).unwrap(),
            "a compact snapshot does not discard the loaded current execution context");
        let mut ended=message("idle",5,"");
        Arc::make_mut(&mut ended).message=json!({"id":"idle","type":"idle","outcome":"succeeded"});
        app.tabs[0].archives.get_mut(&next.id).unwrap().push(ended);
        let text=draw(&mut app,vec![]);
        assert!(text.iter().any(|t|t.starts_with(crate::tr!("Abgeschlossen")) && t.contains(&expected)),"{text:?}");
        assert!(!app.backend.context().data(|d|d.get_temp::<bool>(egui::Id::new("test-intent-footer-active"))).unwrap());
        app.tabs[0].selected_execution=Some(root);
        let intent=app.tabs[0].intent.unwrap();
        app.write("input","POST",format!("/v1/tasks/{intent}/inputs"),
            json!({"request_id":RequestId::new(),"prompt":"Followup","images":[],"files":[],"delivery":"steer"}));
        draw(&mut app,vec![]);
        assert!(app.backend.context().data(|d|d.get_temp::<bool>(egui::Id::new("test-intent-footer-active"))).unwrap(),
            "submission starts the dots immediately, independently of a historical section selection");
    }
}

#[test]
fn compact_header_keeps_navigation_before_acceptance_in_both_languages() {
    for language in [crate::i18n::Language::German,crate::i18n::Language::English] {
        crate::i18n::set_language(language);
        for width in [320.,550.,1000.] {
            let ctx=egui::Context::default();
            crate::app::configure_style(&ctx);
            let _=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,180.))),..Default::default()},|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    let ([more,jump],accept)=design::intent_history_content_header(ui,"Long Intent title that must elide",[
                        (egui_phosphor::regular::DOTS_THREE,crate::tr!("Statistik"),None),
                        (egui_phosphor::regular::LIST,crate::tr!("Zu Abschnitt springen"),None)],
                        Some((crate::tr!("Warten auf Abnahme"),crate::app::PURPLE)),
                        Some((egui_phosphor::regular::CHECK,crate::tr!("Abgeschlossen"),None)), Default::default());
                    let pill=ui.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-title-pill"))).unwrap();
                    let accept=accept.unwrap();
                    assert!(pill.right()<=jump.rect.left());
                    assert!(jump.rect.right()<=accept.rect.left());
                    assert!(accept.rect.right()<=more.rect.left());
                    assert!(more.rect.right()<=width);
                    assert!((pill.center().y-jump.rect.center().y).abs()<4.);
                });
            });
        }
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn unified_tool_click_opens_details_and_keeps_live_output() {
    let (mut app,_,command)=setup();
    let ctx=app.backend.context().clone();
    let tool=|revision,output|Arc::new(ArchivedMessage {sequence:revision,sample_revision:revision,captured_unix_ms:revision,
        message:json!({"id":"tool-message","type":"assistant","content":[{
            "type":"tool","callId":"call","name":"shell","state":{"status":"running",
                "input":{"command":"inspect-file"},"output":output}}]})});
    app.tabs[0].archives.insert(command,vec![tool(1,"initial tool detail")]);
    draw(&mut app,vec![]);
    draw(&mut app,vec![]);
    let mut group=None;
    ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),..Default::default()},|ctx|app.draw_shell(ctx))
        .shapes.iter().for_each(|s|if let egui::Shape::Text(t)=&s.shape {
            if t.galley.text()==format!("+ {}",crate::tr!("1 Befehl")) {group=Some(t.pos+t.galley.size()*0.5);}
        });
    draw(&mut app,crate::tests::click_events(group.expect("collapsed tool group")));
    draw(&mut app,vec![]);
    let mut point=None;
    ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),..Default::default()},|ctx|app.draw_shell(ctx))
        .shapes.iter().for_each(|s|if let egui::Shape::Text(t)=&s.shape {
            if t.galley.text().ends_with("shell inspect-file") {point=Some(t.pos+t.galley.size()*0.5);}
        });
    draw(&mut app,crate::tests::click_events(point.expect("tool call")));
    assert!(draw(&mut app,vec![]).iter().any(|t|t.contains("initial tool detail")));
    app.tabs[0].archives.insert(command,vec![tool(2,"updated tool detail")]);
    let text=draw(&mut app,vec![]);
    assert!(text.iter().any(|t|t.contains("updated tool detail")));
    assert!(!text.iter().any(|t|t.contains("initial tool detail")));
}

#[test]
fn unified_saved_native_form_loads_selects_and_submits_through_the_answer_composer() {
    let mut question=crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    let (mut app,_,command)=setup();
    question.command_id=command;
    question.session_id=agent_session_id(command);
    question.external.payload=json!({"title":"Questions","metadata":{"kind":"question"},"fields":[{
        "key":"q0","title":"Choose implementation","description":"Which approach?","type":"string","required":true,
        "options":[{"value":"safe","label":"Use the safe approach"}]
    }]});
    let full=question.clone();
    question.external.payload=json!({"_factory_metadata_only":true,"title":"Questions"});
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions=vec![question];
    app.tabs[0].archives.insert(command,vec![Arc::new(ArchivedMessage {
        sequence:1,sample_revision:1,captured_unix_ms:1,
        message:json!({"id":"native-question","type":"assistant","content":[{
            "type":"tool","callId":"question-call","name":"question","state":{"status":"running","input":{
                "questions":[{"header":"Choose implementation","question":"Which approach?",
                    "options":[{"label":"Use the safe approach"}]}]}}}]}),
    })]);
    draw(&mut app,vec![]);
    assert!(app.tabs[0].question_details_loading.contains(&full.id));
    app.backend.emit_for_test(crate::backend::Event::SessionQuestions(app.tabs[0].root,vec![full.id],Ok(vec![full.clone()])));
    app.receive();
    let ctx=app.backend.context().clone();
    let rect=|id|ctx.data(|d|d.get_temp::<egui::Rect>(id)).expect("answer control must be rendered");
    for _ in 0..3 {draw(&mut app,vec![]);}
    let option=rect(egui::Id::new(("test-question-option","Use the safe approach")));
    draw(&mut app,crate::tests::click_events(option.left_center()+egui::vec2(6.,0.)));
    assert_eq!(app.settings.question_drafts[0].values["q0"],"safe");
    draw(&mut app,vec![]);
    let submit=rect(egui::Id::new(("test-session-prompt-submit",command)));
    draw(&mut app,crate::tests::click_events(submit.center()));
    assert_eq!(app.settings.pending.len(),1);
    assert_eq!(app.settings.pending[0].path,format!("/v1/questions/{}/answer",full.id));
    assert_eq!(app.settings.pending[0].body["answer"],json!({"q0":"safe"}));
    draw(&mut app,crate::tests::click_events(submit.center()));
    assert_eq!(app.settings.pending.len(),1,"a pending answer must not be sent twice");
}

#[test]
fn unified_generic_form_uses_one_inline_submit_and_queued_answers_do_not_block_the_next_question() {
    let mut template=crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    let (mut app,_,command)=setup();
    // Both questions belong to this execution, not the independently created fixture session.
    template.session_id=app.tabs[0].intent_history.commands[&command].session_id();
    let mut queued=template.clone();
    queued.command_id=command;
    queued.state=QuestionState::AnswerQueued;
    queued.external.payload=json!({"fields":[{"key":"q0","title":"Previous choice","type":"string",
        "options":[{"value":"old","label":"Previous option"}]}]});
    let mut generic=template;
    generic.id=QuestionId::new();
    generic.command_id=command;
    generic.external.payload=json!({"fields":[{
        "key":"confirmed","title":"Confirm saved form","type":"boolean","required":true,"default":true
    }]});
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions=vec![queued,generic.clone()];
    let ctx=app.backend.context().clone();
    for _ in 0..3 {draw(&mut app,vec![]);}
    let submit=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-inline-question-submit",generic.id))))
        .expect("generic forms need an inline answer action");
    let text=draw(&mut app,vec![]);
    assert_eq!(text.iter().filter(|text|text.as_str()=="Confirm saved form *").count(),1,
        "the archived question must not create a second form: {text:?}");
    draw(&mut app,crate::tests::click_events(submit.center()));
    assert_eq!(app.settings.pending.len(),1);
    assert_eq!(app.settings.pending[0].path,format!("/v1/questions/{}/answer",generic.id));
    assert_eq!(app.settings.pending[0].body["answer"],json!({"confirmed":true}));
}

#[test]
fn supplements_render_images_and_quiet_right_aligned_receipts_without_dates() {
    let (mut app,_,_)=setup();
    let image=PromptImage {name:"clipboard.png".into(),mime:"image/png".into(),data:"aW1hZ2U=".into()};
    let input:Input=serde_json::from_value(json!({"sequence":1,"request_id":RequestId::new(),
        "command_id":null,"accepted_unix_ms":1798067298000u64,"delivered_unix_ms":null,
        "processed_unix_ms":null,"prompt":"More candidates","images":[image],"attachments":["notes.txt"]})).unwrap();
    let key=format!("submitted/{:016x}",
        egui::Id::new(("intent-input",input.request_id)).with(0usize).value());
    let ctx=app.backend.context().clone();
    let texture=ctx.load_texture("intent-image",egui::ColorImage::filled([80,60],crate::app::BLUE),Default::default());
    app.previews.insert(key.clone(),Some(Ok(texture)));
    let mut right=0.;
    let output=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,600.))),..Default::default()},|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{
            right=ui.max_rect().right();
            Row::Input(input.clone(),true).show(ui,&mut app,0);
        });
    });
    let mut text=vec![];
    for shape in &output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
    assert!(text.iter().any(|t|t=="More candidates"));
    assert!(text.iter().any(|t|t=="Anhang: notes.txt"));
    assert!(!text.iter().any(|t|t.contains("clipboard.png")||t.contains("2026")));
    assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-image-surface",&key)))).is_some());
    let receipt=output.shapes.iter().find_map(|s|match &s.shape {
        egui::Shape::Text(t) if t.galley.text()==crate::tr!("Vorgemerkt")=>Some(t),_=>None,
    }).unwrap();
    assert!((receipt.pos.x+receipt.galley.rect.right()-right).abs()<2.);
    assert!(receipt.galley.job.sections.iter().all(|s|s.format.color==MUTED));
}

#[test]
fn factory_actions_are_plain_icon_rows_not_prompt_blocks() {
    let (mut app,_,_)=setup();
    let event=TaskHistoryEntry {sequence:1,created_unix_ms:1798067298000,
        message:"Aufgabe eingereiht".into(),level:factory_protocol::TaskHistoryLevel::Info,
        log:Some("Original detail".into()),command_id:None,factory_order:None,command_state:None};
    let ctx=app.backend.context().clone();
    let output=ctx.run(egui::RawInput::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{Row::Event(event.clone()).show(ui,&mut app,0);});
    });
    let mut text=vec![];
    for s in &output.shapes {crate::tests::shape_text(&s.shape,&mut text);}
    assert_eq!(text,vec![egui_phosphor::regular::FACTORY,"Aufgabe eingereiht","Original detail"]);
    assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Vec(_))));
}

#[test]
fn pending_native_form_in_unified_intent_can_be_selected_and_submitted_after_detail_load() {
    let (mut app,_,command) = setup();
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = command;
    question.session_id = agent_session_id(command);
    question.external.payload = json!({"title":"Questions","fields":[{
        "key":"q0","type":"string","title":"Quelldaten für YOLO-720","custom":true,
        "options":[{"label":"Quelldaten bereitstellen","value":"Quelldaten bereitstellen"},
            {"label":"Nur Worktree verfügbar","value":"Nur Worktree verfügbar"}]
    }]});
    let mut metadata = question.clone();
    metadata.external.payload = json!({"_factory_metadata_only":true});
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].status = TicketState::ImplementationNeedsReply;
    snapshot.questions = vec![metadata];
    app.tabs[0].intent_history.payload.value.as_mut().unwrap().status = TicketState::ImplementationNeedsReply;
    draw(&mut app,vec![]);
    let root = app.tabs[0].root;
    app.backend.emit_for_test(crate::backend::Event::SessionQuestions(root,vec![question.id],Ok(vec![question.clone()])));
    app.receive();
    let mut text = vec![];
    for _ in 0..3 { text = draw(&mut app,vec![]); }
    assert!(text.iter().any(|text|text=="Quelldaten bereitstellen"),
        "A native form must offer its choices, not just a disabled answer editor: {text:?}");
    let option = app.backend.context().data(|data|data.get_temp::<egui::Rect>(
        egui::Id::new(("test-question-option","Quelldaten bereitstellen")))).unwrap();
    assert!(option.center().y < 900.0,"Choice must be on screen: {option:?}");
    draw(&mut app,crate::tests::click_events(option.left_center()+egui::vec2(6.0,0.0)));
    draw(&mut app,vec![]);
    assert_eq!(app.settings.question_drafts.iter().find(|draft|draft.question==question.id)
        .map(|draft|&draft.values["q0"]),Some(&json!("Quelldaten bereitstellen")),
        "Selecting a visible choice must preserve the answer draft");
    assert!(app.backend.context().data(|data|data.get_temp::<bool>(
        egui::Id::new(("test-session-prompt-enabled",command)))).unwrap(),
        "A valid selected answer must enable submit");
    let submit = app.backend.context().data(|data|data.get_temp::<egui::Rect>(
        egui::Id::new(("test-session-prompt-submit",command)))).unwrap();
    draw(&mut app,crate::tests::click_events(submit.center()));
    let request = app.settings.pending.iter().find(|request|
        request.path==format!("/v1/questions/{}/answer",question.id)).expect("Answer must be queued");
    assert_eq!(request.body["answer"],json!({"q0":"Quelldaten bereitstellen"}));
}

#[test]
fn stale_form_details_reload_once_and_failed_loads_do_not_loop_or_render_an_invalid_form() {
    let (mut app,_,command) = setup();
    let mut old = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    old.command_id = command;
    old.session_id = agent_session_id(command);
    let mut current = old.clone();
    current.update_seq = Revision(old.update_seq.0+1);
    current.external.payload = json!({"_factory_metadata_only":true});
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions = vec![current.clone()];
    app.tabs[0].question_details.insert(old.id,old);
    draw(&mut app,vec![]);
    assert!(app.tabs[0].question_details_loading.contains(&current.id),
        "An old cached revision must not suppress the current form request");
    let root = app.tabs[0].root;
    app.backend.emit_for_test(crate::backend::Event::SessionQuestions(root,vec![current.id],Err("HTTP 503".into())));
    app.receive();
    for _ in 0..3 {
        let text = draw(&mut app,vec![]);
        assert!(app.tabs[0].question_details_loading.is_empty(),
            "A failed read must not be re-enqueued on each render frame");
        assert!(text.iter().any(|text|text==crate::tr!("Erneut versuchen")));
        assert!(!text.iter().any(|text|text.contains("Frageformat")));
    }
}

#[test]
fn unified_phase_composer_locks_only_sending_and_keeps_one_draft() {
    for language in [crate::i18n::Language::German,crate::i18n::Language::English] {
        crate::i18n::set_language(language);
        let (mut app,intent,_)=setup();
        crate::i18n::set_language(language);
        for _ in 0..3 {draw(&mut app,vec![]);}
        let stable=CommandId(intent.0);
        app.session_prompts.get_mut(&stable).unwrap().draft.prompt="Entwurf über alle Phasen".into();
        for (phase,label,enabled,menu) in [
            (TicketState::Ready,crate::tr!("Ergänzen"),true,false),
            (TicketState::ImplementationPreparing,crate::tr!("Ergänzen"),true,false),
            (TicketState::InProgress,crate::tr!("Reinrufen"),true,true),
            (TicketState::Validating,crate::tr!("Senden"),false,false),
            (TicketState::IntegrationQueued,crate::tr!("Senden"),false,false),
            (TicketState::TargetMainPending,crate::tr!("Senden"),false,false),
            (TicketState::WaitingAcceptance,crate::tr!("Nacharbeit anfordern"),true,false),
        ] {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status=phase;
            let text=draw(&mut app,vec![]);
            assert!(text.iter().any(|t|t==label),"{phase:?}: {text:?}");
            let ctx=app.backend.context();
            assert_eq!(ctx.data(|d|d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled",stable)))).unwrap(),enabled,"{phase:?}");
            assert_eq!(app.session_prompts[&stable].draft.prompt,"Entwurf über alle Phasen");
            assert!(!text.iter().any(|t|t==crate::tr!("Nach Abschluss senden")));
            assert_eq!(app.session_prompts.len(),1);
            if menu {
                let rect=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-session-delivery-menu"))).unwrap();
                draw(&mut app,crate::tests::click_events(rect.center()));
                let text=draw(&mut app,vec![]);
                assert!(!text.iter().any(|t|t==crate::tr!("Nach Abschluss senden")));
                assert!(text.iter().any(|t|t==crate::tr!("Beim nächsten Schritt senden")));
                assert!(text.iter().any(|t|t==crate::tr!("Unterbrechen und sofort senden")));
                draw(&mut app,vec![egui::Event::Key {key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE}]);
            }
        }
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status=TicketState::Validating;
        draw(&mut app,vec![]);
        let rect=app.backend.context().data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-task-prompt"))).unwrap();
        draw(&mut app,crate::tests::click_events(rect.center()));
        draw(&mut app,vec![egui::Event::Text(" Zusätzlicher Entwurf".into())]);
        assert!(app.session_prompts[&stable].draft.prompt.contains("Zusätzlicher Entwurf"));
        assert!(app.settings.pending.is_empty());
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn supplement_before_any_native_session_has_a_durable_intent_target() {
    let (mut app,intent,_)=setup();
    let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].status=TicketState::Ready;
    s.tickets[0].execution_command=None;
    s.commands.clear();
    app.tabs[0].intent_history.commands.clear();
    app.tabs[0].phase_commands.clear();
    for _ in 0..3 {draw(&mut app,vec![]);}
    let stable=CommandId(intent.0);
    app.session_prompts.get_mut(&stable).unwrap().draft.prompt="Zusatz vor dem Start".into();
    draw(&mut app,vec![]);
    let rect=app.backend.context().data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit",stable)))).unwrap();
    draw(&mut app,crate::tests::click_events(rect.center()));
    let [request]=app.settings.pending.as_slice() else{panic!("one durable input expected")};
    assert_eq!(request.path,format!("/v1/tasks/{intent}/inputs"));
    assert_eq!(request.body["delivery"],"steer");
    let request=request.clone();
    let request_id=serde_json::from_value(request.body["request_id"].clone()).unwrap();
    app.backend.emit_for_test(crate::backend::Event::Request(request.id,Ok(json!(factory_protocol::intent_history::InputReceipt {
        sequence:1,request_id,ticket_id:intent,accepted_unix_ms:100,
    }))));
    app.receive();
    draw(&mut app,vec![]);
    let input=&app.tabs[0].intent_history.inputs[&1];
    assert_eq!(input.prompt,"Zusatz vor dem Start");
    assert_eq!(input.delivered_unix_ms,None);
    assert_eq!(input.processed_unix_ms,None);
    assert!(app.snapshot.as_ref().unwrap().manual_sessions.is_empty());
}

#[test]
fn history_prepend_and_live_tail_preserve_the_readers_native_anchor() {
    let (mut app,_,root)=setup();
    for n in 1..=100 {
        let id=format!("native-{n}");
        app.tabs[0].message_positions.insert(id.clone(),100+n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(message(&id,n,&format!("Native message {n}")));
    }
    for _ in 0..5 {draw(&mut app,vec![]);}
    let ctx=app.backend.context().clone();
    let (scroll,_,_)=ctx.data(|d|d.get_temp::<(egui::Id,egui::Rect,f32)>(egui::Id::new("test-intent-history-scroll"))).unwrap();
    let mut saved=egui::scroll_area::State::load(&ctx,scroll).unwrap();
    saved.offset.y=800.;
    saved.store(&ctx,scroll);
    app.tabs[0].follow=false;
    for _ in 0..5 {draw(&mut app,vec![]);}
    let prior=app.tabs[0].intent_history.anchor.unwrap();
    for n in 1..=20 {
        let id=format!("older-{n}");
        app.tabs[0].message_positions.insert(id.clone(),n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(message(&id,100+n,&format!("Older native {n}")));
    }
    app.tabs[0].history_prepended=true;
    for _ in 0..8 {draw(&mut app,vec![]);}
    let after=app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(after.0,prior.0);
    assert!((after.1-prior.1).abs()<2.,"before={prior:?} after={after:?}");
    assert!(!app.tabs[0].follow);
    app.tabs[0].message_positions.insert("live-tail".into(),10000);
    app.tabs[0].archives.get_mut(&root).unwrap().push(message("live-tail",200,"New live message"));
    for _ in 0..5 {draw(&mut app,vec![]);}
    let tail=app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(tail.0,prior.0);
    assert!((tail.1-prior.1).abs()<2.);
    assert!(!app.tabs[0].follow);
}

#[test]
fn prepending_tools_preserves_the_visible_call_inside_an_expanded_shared_group() {
    let (mut app,_,root)=setup();
    let tool=|id:&str,sequence|Arc::new(ArchivedMessage {sequence,sample_revision:1,captured_unix_ms:sequence,
        message:json!({"id":id,"type":"assistant","content":[{"type":"tool","id":format!("call-{id}"),"name":"read",
            "state":{"status":"completed","input":{"path":id},"output":"Full native tool output"}}]})});
    for n in 1..=30 {
        let id=format!("tool-{n}");
        app.tabs[0].message_positions.insert(id.clone(),100+n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(tool(&id,n));
    }
    for _ in 0..3 {draw(&mut app,vec![]);}
    let ctx=app.backend.context().clone();
    let frame=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),..Default::default()},|ctx|app.draw_shell(ctx));
    let group=frame.shapes.iter().find_map(|shape|match &shape.shape {
        egui::Shape::Text(text) if text.galley.text().starts_with("+ ")=>
            Some(egui::Rect::from_min_size(text.pos,text.galley.size())),_=>None,
    }).expect("shared collapsed tool group");
    draw(&mut app,crate::tests::click_events(group.center()));
    for _ in 0..4 {draw(&mut app,vec![]);}
    let (scroll,_,_)=ctx.data(|d|d.get_temp::<(egui::Id,egui::Rect,f32)>(egui::Id::new("test-intent-history-scroll"))).unwrap();
    let mut saved=egui::scroll_area::State::load(&ctx,scroll).unwrap();
    saved.offset.y=800.;
    saved.store(&ctx,scroll);
    app.tabs[0].follow=false;
    for _ in 0..5 {draw(&mut app,vec![]);}
    let prior=app.tabs[0].intent_history.anchor.unwrap();
    for n in 1..=5 {
        let id=format!("older-tool-{n}");
        app.tabs[0].message_positions.insert(id.clone(),n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(tool(&id,100+n));
    }
    app.tabs[0].history_prepended=true;
    for _ in 0..8 {draw(&mut app,vec![]);}
    let after=app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(prior.0,after.0);
    assert!((prior.1-after.1).abs()<2.,"before={prior:?} after={after:?}");
}

#[test]
fn a_revised_message_above_the_viewport_preserves_native_identity_order_and_scroll() {
    let (mut app,_,root)=setup();
    for n in 1..=80 {
        let id=format!("native-{n}");
        app.tabs[0].message_positions.insert(id.clone(),n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(message(&id,n,&format!("Original {n}")));
    }
    for _ in 0..4 {draw(&mut app,vec![]);}
    let ctx=app.backend.context().clone();
    let (scroll,_,_)=ctx.data(|d|d.get_temp::<(egui::Id,egui::Rect,f32)>(egui::Id::new("test-intent-history-scroll"))).unwrap();
    let mut saved=egui::scroll_area::State::load(&ctx,scroll).unwrap();
    saved.offset.y=800.;
    saved.store(&ctx,scroll);
    app.tabs[0].follow=false;
    for _ in 0..5 {draw(&mut app,vec![]);}
    let prior=app.tabs[0].intent_history.anchor.unwrap();
    let order=app.tabs[0].intent_history.layout.clone();
    let entry=&mut app.tabs[0].archives.get_mut(&root).unwrap()[0];
    let revision=Arc::make_mut(entry);
    revision.sample_revision+=1;
    revision.message["text"]=json!("Revised native output\n\n".repeat(25));
    for _ in 0..8 {draw(&mut app,vec![]);}
    let after=app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(app.tabs[0].intent_history.layout,order);
    assert_eq!(prior.0,after.0);
    assert!((prior.1-after.1).abs()<2.,"before={prior:?} after={after:?}");
    let (_,_,offset)=ctx.data(|d|d.get_temp::<(egui::Id,egui::Rect,f32)>(egui::Id::new("test-intent-history-scroll"))).unwrap();
    assert!(offset>900.,"the revised prefix changed height, rather than only its text");
}

#[test]
fn repeated_native_archives_keep_the_original_turn_owner_and_full_text() {
    let (app,_,root)=setup();
    let original=app.snapshot.as_ref().unwrap().commands[0].clone();
    let mut next=original.clone();
    next.id=CommandId::new();
    next.created_unix_ms=original.created_unix_ms+1;
    next.agent_spec.as_mut().unwrap().continuation=Some(SessionContinuation {root_command_id:root,previous_command_id:root});
    let commands=BTreeMap::from([(root,original),(next.id,next.clone())]);
    let mut entries=vec![(next.id,message(&agent_message_id(root),1,"Original input")),
        (next.id,message("first-answer",2,"Keep the complete first answer")),
        (next.id,message(&agent_message_id(next.id),3,"Rework input")),
        (next.id,message("second-answer",4,"Keep the complete next answer"))];
    let bodies=entries.iter().map(|(_,m)|m.message.clone()).collect::<Vec<_>>();
    order_runs(&commands,&mut entries);
    assert_eq!(entries.iter().map(|(c,_)|*c).collect::<Vec<_>>(),vec![root,root,next.id,next.id]);
    assert_eq!(entries.iter().map(|(_,m)|m.message.clone()).collect::<Vec<_>>(),bodies);
}

#[test]
fn section_menu_scrolls_within_the_complete_document_without_archive_requests() {
    let (mut app,_,root)=setup();
    let mut target=app.tabs[0].intent_history.commands[&root].clone();
    target.id=CommandId::new();
    target.created_unix_ms=target.created_unix_ms.saturating_sub(100);
    let mut gap=target.clone();
    gap.id=CommandId::new();
    gap.created_unix_ms+=50;
    app.tabs[0].intent_history.commands.insert(target.id,target.clone());
    app.tabs[0].intent_history.commands.insert(gap.id,gap.clone());
    for command in [target.id,gap.id] {app.tabs[0].initialized.insert(command);}
    app.tabs[0].archives.insert(target.id,vec![message("target-answer",1,"Target answer")]);
    app.tabs[0].archives.insert(gap.id,vec![message("gap-answer",2,"Gap answer")]);
    for _ in 0..3 {draw(&mut app,vec![]);}
    let ctx=app.backend.context().clone();
    let menu=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-jump-menu"))).unwrap();
    draw(&mut app,crate::tests::click_events(menu.center()));
    draw(&mut app,vec![]);
    let option=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-intent-section-choice",target.id)))).unwrap();
    let request=app.next_request;
    draw(&mut app,crate::tests::click_events(option.center()));
    for _ in 0..5 {draw(&mut app,vec![]);}
    assert_eq!(app.next_request,request);
    assert!(app.tabs[0].loading.is_empty());
    assert_eq!(app.tabs[0].intent_history.jump,None);
    assert!(!app.tabs[0].follow);
    assert!(app.tabs[0].initialized.contains(&gap.id));
}

#[test]
fn full_history_keeps_factory_events_before_the_first_execution() {
    let (mut app,_,root)=setup();
    let created=app.tabs[0].intent_history.commands[&root].created_unix_ms;
    app.tabs[0].intent_history.events.insert(1,TaskHistoryEntry {
        sequence:1,created_unix_ms:created.saturating_sub(1),
        message:"Factory admission before native execution".into(),
        level:factory_protocol::TaskHistoryLevel::Info,log:Some("Full original Factory detail".into()),
        command_id:None,factory_order:None,command_state:None,
    });
    let mut text=vec![];
    for _ in 0..4 {text=draw(&mut app,vec![]);}
    assert!(text.iter().any(|t|t=="Factory admission before native execution"));
    assert!(text.iter().any(|t|t=="Full original Factory detail"));
}

#[test]
fn unified_history_keeps_intent_settings_and_recovery_controls() {
    let (mut app,intent,command)=setup();
    let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.commands[0].agent_spec.as_mut().unwrap().role=MERGER_ROLE.into();
    s.commands[0].state=CommandState::Failed;
    s.tickets[0].status=TicketState::MergerExhausted;
    s.intent_problems.push(factory_protocol::IntentProblem {
        ticket_id:intent,command_id:command,reason:"Merge fixture failed".into(),solution:None,mcp:None,
    });
    app.tabs[0].intent_settings.value=Some(None);
    let mut text=vec![];
    for _ in 0..4 {text=draw(&mut app,vec![]);}
    assert!(text.iter().any(|t|t=="Merge fixture failed"),"{text:?}");
    assert!(text.iter().any(|t|t=="Settings"),"{text:?}");
    assert!(app.backend.context().data(|d|d.get_temp::<egui::Rect>(
        egui::Id::new(("test-intent-recovery-complete",intent)))).is_some());
}

#[test]
fn unified_history_shows_native_archive_failures_inside_the_document() {
    let (mut app,_,command)=setup();
    app.tabs[0].archive_errors.insert(command,"Native archive fixture unavailable".into());
    let mut text=vec![];
    for _ in 0..4 {text=draw(&mut app,vec![]);}
    assert!(text.iter().any(|t|t=="Native archive fixture unavailable"),"{text:?}");
    assert!(text.iter().any(|t|t==crate::tr!("Erneut versuchen")),"{text:?}");
}

#[test]
fn original_order_and_settings_do_not_require_loading_all_native_history() {
    let (mut app,intent,command)=setup();
    let payload=app.tabs[0].intent_history.payload.value.as_mut().unwrap();
    payload.prompt=Some("Complete original order with older sessions still unloaded".into());
    app.tabs[0].older_cursors.insert(command,10);
    app.intent_context_next.insert(intent,123);
    app.tabs[0].intent_settings.value=Some(None);
    let mut text=vec![];
    for _ in 0..4 {text=draw(&mut app,vec![]);}
    assert!(text.iter().any(|t|t=="Complete original order with older sessions still unloaded"),"{text:?}");
    assert!(text.iter().any(|t|t=="Settings"),"{text:?}");
}
