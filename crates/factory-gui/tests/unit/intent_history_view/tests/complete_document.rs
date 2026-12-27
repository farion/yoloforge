#[test]
fn complete_document_publishes_all_runs_and_subagents_without_scroll_reads() {
    let (mut app,intent,root)=setup();
    app.tabs[0].intent_history.presented=false;
    app.tabs[0].initialized.clear();
    let mut command=app.tabs[0].intent_history.commands[&root].clone();
    command.state=CommandState::Succeeded;
    let mut older=command.clone();older.id=CommandId::new();older.created_unix_ms=0;
    let payload=app.tabs[0].intent_history.payload.value.clone().unwrap();
    let context=factory_protocol::desktop_reads::IntentContext {
        review_outcomes:Default::default(),integration:None,integration_pending:false,
        problem:None,runner_offline:false,intent:factory_protocol::desktop_reads::IntentRow::from_ticket(&payload),
        streams:vec![],commands:vec![older.clone(),command],questions:vec![],next_before:None,
    };
    let result=message("subagent",2,
        "<background-result kind=\"subagent\" state=\"completed\">\nEntire subagent result\n</background-result>");
    let mut result=(*result).clone();result.message["type"]=json!("user");
    let window=|entries:Vec<ArchivedMessage>|factory_protocol::ArchiveWindow {
        entries,positions:Default::default(),next_before:None,next_after:2,
        latest_sequence:2,more_newer:false,status:None,
    };
    let mut document=factory_protocol::desktop_reads::IntentDocument {
        context,payload,archives:[
            (older.id,window(vec![(*message("old-answer",1,"Entire old answer")).clone()])),
            (root,window(vec![result])),
        ].into_iter().collect(),inputs:InputPage {entries:vec![],next_before:None},
        history:TaskHistoryPage {entries:vec![],next_before:None},
        settings:factory_protocol::IntentSettings {revision:Revision(1),include_project_knowledge:true,
            grill_me:false,local_mcps:vec![],models:None},
    };
    assert!(document.is_complete());
    document.archives.get_mut(&older.id).unwrap().next_before=Some(1);
    assert!(!document.is_complete(),"historical archive pages must not be published");
    document.archives.get_mut(&older.id).unwrap().next_before=None;
    let removed=document.archives.remove(&older.id).unwrap();
    assert!(!document.is_complete(),"missing older executions must not be published");
    document.archives.insert(older.id,removed);
    receive_document(&mut app,intent,document);
    let started=Instant::now();
    for _ in 0..16 {draw(&mut app,vec![]);if app.tabs[0].intent_history.presented {break;}}
    assert!(app.tabs[0].intent_history.presented);
    assert!(started.elapsed()<Duration::from_secs(1),"complete document layout exceeded one second");
    assert_eq!(app.tabs[0].archives[&root][0].message["text"],
        "<background-result kind=\"subagent\" state=\"completed\">\nEntire subagent result\n</background-result>");
    assert_eq!(app.tabs[0].archives[&older.id].len(),1);
    let request=app.next_request;
    for _ in 0..3 {
        draw(&mut app,vec![egui::Event::MouseWheel {unit:egui::MouseWheelUnit::Point,
            delta:egui::vec2(0.,100000.),modifiers:Default::default()}]);
    }
    assert_eq!(app.next_request,request,"scrolling must not request historical data");
    assert!(app.tabs[0].loading.is_empty());
}
