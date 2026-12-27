use super::*;
#[test]
fn sync_queue_distinguishes_waiting_from_running_and_finished_work() {
    use crate::conversation::TaskStatus;
    let mut job=task(7,CommandId::new());
    job.progress.status=IntegrationStatus::Queued;
    job.progress.working=false;
    assert_eq!(progress_task_status(&job.progress),TaskStatus::Waiting);
    assert_eq!(progress_status(&job.progress),crate::tr!("Wartet auf Git Merge"));
    job.progress.working=true;
    assert_eq!(progress_task_status(&job.progress),TaskStatus::Running);
    for validation in ["queued","succeeded","interrupted"] {
        job.progress.status=IntegrationStatus::Proposed;
        job.progress.validation_state=Some(validation.into());
        job.progress.working=false;
        assert_eq!(progress_task_status(&job.progress),TaskStatus::Waiting);
    }
    job.progress.validation_state=Some("running".into());
    job.progress.working=true;
    assert_eq!(progress_task_status(&job.progress),TaskStatus::Running);
    job.progress.blocker=Some("git_failed".into());
    assert_eq!(progress_task_status(&job.progress),TaskStatus::Failed);
    job.progress.status=IntegrationStatus::Integrated;
    assert_eq!(progress_task_status(&job.progress),TaskStatus::Succeeded);
}

#[test]
fn sync_queue_renders_waiting_clock_and_status_in_yellow() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();open(&mut app,project);
    let mut running=task(7,CommandId::new());
    running.title=None;running.source="desktop/id".into();running.source_name=Some("Desktop".into());
    running.progress.status=IntegrationStatus::Proposed;
    running.progress.validation_state=Some("running".into());
    let mut waiting=running.clone();
    waiting.integration=8;waiting.progress.integration=8;
    waiting.progress.status=IntegrationStatus::Queued;waiting.progress.working=false;
    waiting.commands.clear();
    assert_ne!(task_title(&running),task_title(&waiting));
    app.tabs[0].merger_tasks=vec![running,waiting];
    let ctx=app.backend.context().clone();
    let output=ctx.run(egui::RawInput::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{show_tasks(ui,&mut app,0,&[]);});
    });
    for label in [egui_phosphor::regular::CLOCK,crate::tr!("Wartet auf Git Merge")] {
        assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
            if text.galley.job.text.contains(label)
            && text.galley.job.sections.iter().all(|section|section.format.color==crate::app::AMBER))),
            "waiting clock and label must be yellow: {label}");
    }
}

#[test]
fn validation_task_titles_name_the_intent_without_claiming_a_repair() {
    let mut job=task(7,CommandId::new());
    job.intent_key=Some("YOLO-123".into());
    for state in ["queued","running"] {
        job.progress.validation_state=Some(state.into());
        assert_eq!(task_title(&job),"YOLO-123 für die Integration validieren");
    }
    job.intent_key=None;
    assert_eq!(task_title(&job),"Integration #7 validieren");
    assert_eq!(fallback_task_title("integration/7",&[]),"Integration #7 verarbeiten");
    assert_eq!(fallback_task_title("command/test",&[]),"Integrator-Auftrag");
    assert_eq!(fallback_task_title("workspace",&[]),"Sync durchführen");
}

#[test]
fn standalone_successful_validation_renders_as_validation_not_sync_repair() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();open(&mut app,project);
    let run=factory_protocol::project_checks::Run {id:RequestId::new(),integration:1232,
        project,commit:"a".repeat(40),state:"succeeded".into(),runner:None,
        started_ms:10,queued_ms:Some(10),finished_ms:Some(20),exit_code:Some(0),
        log:String::new(),engineer:None,next_action:String::new()};
    let rows=vec![crate::conversation::TranscriptRow::Factory(TimelineStep::Validation(std::sync::Arc::new(run)))];
    assert_eq!(fallback_task_title("integration/1232",&rows),"Integration #1232 validieren");
    let ctx=app.backend.context().clone();
    let output=ctx.run(egui::RawInput::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{show_tasks(ui,&mut app,0,&rows);});
    });
    assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
        if text.galley.text().contains("Integration #1232 validieren"))));
    assert!(!output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
        if text.galley.text().contains("Sync reparieren"))));
}

#[test]
fn concise_task_titles_use_server_intent_numbers_and_named_sync_endpoints() {
    let mut job=task(7,CommandId::new());
    job.intent_key=Some("YOLO-123".into());job.title=Some("foobar".into());
    assert_eq!(task_title(&job),"YOLO-123 „foobar“ integrieren");
    job.title=None;job.intent_key=None;job.source="personal/id".into();job.source_name=Some("Laptop".into());
    assert_eq!(task_title(&job),"Sync reparieren · Laptop · #7");
    job.progress.status=IntegrationStatus::Integrated;
    job.source="desktop/id".into();job.source_name=Some("Desktop (Linux)".into());
    assert_eq!(task_title(&job),"Sync durchführen · Desktop (Linux) · #7");
    job.source="release/id".into();job.source_name=None;
    assert_eq!(task_title(&job),"Release-Ergebnis integrieren · #7");
}

#[test]
fn intent_git_pages_finish_without_a_project_tab_and_have_independent_cursors() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    let intent=app.snapshot.as_ref().unwrap().tickets[0].id;
    open(&mut app,project);
    app.tabs[0].merger=false;
    app.tabs[0].intent=Some(intent);
    app.tabs[0].merger_tasks=vec![task(7,CommandId::new())];
    let ctx=app.backend.context().clone();
    ctx.data_mut(|d|{
        d.insert_temp(task_cache_id("task-git-loading",project,7,Some(intent)),true);
        d.insert_temp(task_cache_id("task-git-next",project,7,None),Some(100u64));
    });
    for sequence in [11,10,10] {
        receive_task(&mut app,project,7,Some(intent),Ok(MergerView {
            git_integration:Some(7),git_next_before:Some(sequence),
            git_operations:vec![MergerGitOperation {sequence,batch:None,batch_failed:false,integration:Some(7),
                started_ms:sequence,finished_ms:sequence,directory:"/factory".into(),arguments:vec!["merge-tree".into()],
                exit_code:Some(0),spawn_failed:false}],..Default::default()
        }));
    }
    assert_eq!(app.tabs[0].merger_git.len(),2,"older pages append without duplicating invocations");
    assert_eq!(ctx.data(|d|d.get_temp::<bool>(task_cache_id("task-git-loading",project,7,Some(intent)))),Some(false));
    assert_eq!(ctx.data(|d|d.get_temp::<bool>(task_cache_id("task-git-loaded",project,7,Some(intent)))),Some(true));
    assert_eq!(ctx.data(|d|d.get_temp::<Option<u64>>(task_cache_id("task-git-next",project,7,Some(intent)))),Some(Some(10)));
    assert_eq!(ctx.data(|d|d.get_temp::<Option<u64>>(task_cache_id("task-git-next",project,7,None))),Some(Some(100)));
}

#[test]
fn task_git_pages_merge_without_changing_the_global_cursor_or_other_tasks() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();open(&mut app,project);
    app.tabs[0].merger_git_next=Some(100);
    app.tabs[0].merger_reading=true;
    let git=MergerGitOperation {sequence:11,batch:None,batch_failed:false,integration:Some(7),
        started_ms:10,finished_ms:11,directory:"/factory".into(),arguments:vec!["merge-tree".into()],
        exit_code:Some(0),spawn_failed:false};
    for _ in 0..2 {
        receive_task(&mut app,project,7,None,Ok(MergerView {git_integration:Some(7),git_next_before:Some(11),
            git_operations:vec![git.clone()],..Default::default()}));
    }
    assert_eq!(app.tabs[0].merger_git.len(),1);
    assert_eq!(app.tabs[0].merger_git_next,Some(100));
    assert!(app.tabs[0].merger_reading);
    assert_eq!(row_owner(&crate::conversation::TranscriptRow::Factory(TimelineStep::Git(app.tabs[0].merger_git[0].clone())),&[]),"integration/7");
}

#[test]
fn intent_timeline_shows_each_command_and_native_agent_reply_without_parent_groups() {
    use crate::conversation::TranscriptRow;
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();open(&mut app,project);
    let command=app.snapshot.as_ref().unwrap().commands[0].id;
    app.tabs[0].intent=Some(app.snapshot.as_ref().unwrap().tickets[0].id);
    app.tabs[0].merger_tasks=vec![task(7,command)];
    let git=|sequence,action:&str|TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(MergerGitOperation {
        sequence,batch:Some(1),batch_failed:false,integration:Some(7),started_ms:sequence,
        finished_ms:sequence+1,directory:"/factory".into(),arguments:vec![action.into()],
        exit_code:Some(0),spawn_failed:false,
    })));
    let reply=TranscriptRow::Message(command,std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence:1,sample_revision:1,captured_unix_ms:3,
        message:serde_json::json!({"id":"agent-reply","role":"assistant","text":"Native repair reply"}),
    }));
    let rows=vec![git(1,"fetch"),git(2,"status"),reply,git(4,"merge-tree")];
    let ctx=app.backend.context().clone();
    let output=ctx.run(egui::RawInput::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{show_tasks(ui,&mut app,0,&rows);});
    });
    let text=output.shapes.iter().filter_map(|s|match &s.shape {
        egui::Shape::Text(t)=>Some((t.pos,t.galley.text().to_owned())),_=>None,
    }).collect::<Vec<_>>();
    let git=text.iter().filter(|(_,t)|t.contains(egui_phosphor::regular::FACTORY)).collect::<Vec<_>>();
    assert_eq!(git.len(),3,"each deterministic command is visible, including commands in the same batch");
    for action in ["Git fetch", "Git status", "Git Merge"] {
        assert_eq!(text.iter().filter(|(_,t)|t.contains(action)).count(),1,
            "each command caption is rendered once");
    }
    assert!(git.iter().all(|(pos,_)|(pos.x-git[0].0.x).abs()<0.1),"commands have the same top-level indentation");
    let reply=text.iter().find(|(_,t)|t.contains("Native repair reply")).expect("native answer is visible without expanding an agent");
    assert!(git[1].0.y<reply.0.y && reply.0.y<git[2].0.y,"agent output stays between its commands");
    assert!(!text.iter().any(|(_,t)|t.contains("Factory ·") || t.contains("Task 7") || t.contains("OpenCode")));
    assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-integrator-task",project,"integration/7")))).is_none());
}

#[test]
fn expanded_git_rows_are_indented_without_a_factory_prompt_marker() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();open(&mut app,project);
    app.tabs[0].merger_tasks=vec![task(7,CommandId::new())];
    app.tabs[0].merger_tasks[0].intent_key=Some("YOLO-123".into());
    let git=MergerGitOperation {sequence:11,batch:None,batch_failed:false,integration:Some(7),
        started_ms:10,finished_ms:11,directory:"/factory".into(),arguments:vec!["merge-tree".into()],
        exit_code:Some(0),spawn_failed:false};
    app.tabs[0].merger_git.push(std::sync::Arc::new(git));
    let ctx=app.backend.context().clone();
    ctx.data_mut(|d|d.insert_temp(egui::Id::new(("integrator-task",project,"integration/7")),true));
    ctx.data_mut(|d|d.insert_temp(egui::Id::new(("factory-step",(0_u8,"11".to_owned()))),true));
    let output=ctx.run(egui::RawInput::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{
            let rows=timeline_steps(&app.tabs[0]).into_iter().map(crate::conversation::TranscriptRow::Factory).collect::<Vec<_>>();
            show_tasks(ui,&mut app,0,&rows);
        });
    });
    let parent=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-integrator-task",project,"integration/7")))).unwrap();
    let child=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-header"))).unwrap();
    let block=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-block"))).unwrap();
    let text=output.shapes.iter().filter_map(|s|if let egui::Shape::Text(t)=&s.shape {Some(t)} else {None}).collect::<Vec<_>>();
    let parent_text=text.iter().find(|t|t.galley.text().starts_with("- YOLO-123")).unwrap();
    let command=text.iter().find(|t|t.galley.text().starts_with("$ git")).unwrap();
    let header=text.iter().find(|t|t.galley.text().starts_with("- Factory")).unwrap();
    let glyph=ctx.fonts_mut(|f|f.glyph_width(&egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE),'+'));
    assert!((block.left()-(parent_text.pos.x+2.0*glyph)).abs()<1.0,"block starts at the parent's caption");
    assert!((command.pos.x-(header.pos.x+2.0*glyph)).abs()<1.0,"command starts at its own caption");
    assert!(child.left()>parent.left()+40.0);
    assert!(!output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Rect(rect)
        if rect.fill==crate::app::PETROL && rect.rect.width()<=6.0)));
}
fn task(id:u64,command:CommandId)->factory_protocol::project_sync::MergerTask {
    factory_protocol::project_sync::MergerTask {integration:id,source:"intent/test".into(),title:Some(format!("Task {id}")),intent_key:None,source_name:None,
        commands:vec![command],progress:MergerIntegrationProgress {integration:id,status:IntegrationStatus::Conflict,
            commit:None,validation_state:None,branch:None,target_confirmed:false,working:true,blocker:None,delivery_reason:None}}
}

#[test]
fn hierarchical_tasks_keep_parallel_repairs_and_failed_steps_with_their_owner() {
    use crate::conversation::TranscriptRow;
    let a=CommandId::new();let b=CommandId::new();
    let tasks=vec![task(7,a),task(8,b)];
    let message=std::sync::Arc::new(factory_core::ArchivedMessage {sequence:1,sample_revision:1,captured_unix_ms:20,
        message:serde_json::json!({"id":"answer","role":"assistant","text":"Repair output"})});
    assert_eq!(row_owner(&TranscriptRow::Message(a,message.clone()),&tasks),"integration/7");
    assert_eq!(row_owner(&TranscriptRow::Message(b,message),&tasks),"integration/8");
    let run=factory_protocol::project_checks::Run {id:RequestId::new(),integration:7,
        project:ProjectId::new(),commit:"a".repeat(40),state:"failed".into(),runner:None,
        started_ms:15,queued_ms:Some(10),finished_ms:Some(20),exit_code:Some(1),
        log:"validation FAILED".into(),engineer:None,next_action:"repair_product".into()};
    let failed=TimelineStep::Validation(std::sync::Arc::new(run.clone()));
    assert_eq!(failed.completion(),(true,true),"checked means finished, not successful");
    assert_eq!(row_owner(&TranscriptRow::Factory(failed.clone()),&tasks),"integration/7");
    let mut repaired=tasks.clone();repaired[0].progress.status=IntegrationStatus::Integrated;
    assert_eq!(row_owner(&TranscriptRow::Factory(failed.clone()),&repaired),"integration/7");
    assert_eq!(failed.completion(),(true,true),"repair must not rewrite a historical failure");
    let mut retry=run;retry.id=RequestId::new();retry.state="running".into();retry.finished_ms=None;
    assert_eq!(TimelineStep::Validation(std::sync::Arc::new(retry)).completion(),(false,false));
}

#[test]
fn failed_validation_without_a_repair_does_not_invent_an_agent_handoff() {
    for state in ["failed","script_error"] {
        let run=factory_protocol::project_checks::Run {id:RequestId::new(),integration:7,
            project:ProjectId::new(),commit:"a".repeat(40),state:state.into(),runner:None,
            started_ms:10,queued_ms:Some(10),finished_ms:Some(20),exit_code:Some(2),
            log:"validation failed".into(),engineer:None,next_action:"validation_failed".into()};
        let steps=validation_steps(std::iter::once(std::sync::Arc::new(run))).collect::<Vec<_>>();
        assert_eq!(steps.len(),1);
        assert!(matches!(steps[0],TimelineStep::Validation(_)));
        assert_eq!(blocker_label("validation_failed"),crate::tr!("Validierung fehlgeschlagen"));
    }
}

#[test]
fn hierarchical_task_order_appends_without_sorting_on_completion_or_page_updates() {
    let mut order=Vec::new();
    retain_task_order(&mut order,["integration/7","integration/8"].map(str::to_owned).into_iter());
    retain_task_order(&mut order,["integration/8","integration/7","integration/9"].map(str::to_owned).into_iter());
    retain_task_order(&mut order,["integration/1","integration/8"].map(str::to_owned).into_iter());
    assert_eq!(order,["integration/7","integration/8","integration/9","integration/1"]);
}

#[test]
fn hierarchical_git_capture_is_one_task_even_across_pages() {
    use crate::conversation::TranscriptRow;
    let git=MergerGitOperation {sequence:11,batch:Some(10),batch_failed:true,integration:None,
        started_ms:10,finished_ms:11,directory:"/factory".into(),arguments:vec!["fetch".into()],
        exit_code:Some(0),spawn_failed:false};
    let step=TimelineStep::Git(std::sync::Arc::new(git.clone()));
    assert_eq!(row_owner(&TranscriptRow::Factory(step.clone()),&[]),"git-batch/10");
    assert_eq!(step.completion(),(true,false),"a successful step stays successful when another subprocess failed");
    let mut earlier=git.clone();earlier.sequence=10;earlier.exit_code=Some(1);
    assert_eq!(row_owner(&TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(earlier))),&[]),"git-batch/10");
    let mut parallel=git;parallel.batch=Some(12);
    assert_eq!(row_owner(&TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(parallel))),&[]),"git-batch/12");
}

#[test]
fn legacy_git_reads_are_sync_children_not_individual_tasks() {
    use crate::conversation::TranscriptRow;
    for (sequence,operation) in [(1,"symbolic-ref"),(2,"status"),(3,"rev-parse"),(4,"fetch")] {
        let git=MergerGitOperation {sequence,batch:None,batch_failed:false,integration:None,
            started_ms:sequence,finished_ms:sequence,directory:"/factory".into(),arguments:vec![operation.into()],
            exit_code:Some(0),spawn_failed:false};
        assert_eq!(row_owner(&TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(git))),&[]),"sync/legacy");
    }
}

#[test]
fn task_header_uses_transcript_disclosure_and_keeps_result_visible_with_long_titles() {
    let ctx=egui::Context::default();
    let output=ctx.run(egui::RawInput::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{
            ui.set_width(480.0);
            crate::conversation::task_header(ui,&"Long title ".repeat(100),"Commit abcdef123456",crate::app::GREEN,false);
        });
    });
    let texts=output.shapes.iter().filter_map(|shape|match &shape.shape {
        egui::Shape::Text(text)=>Some(text.galley.job.text.as_str()),_=>None,
    }).collect::<Vec<_>>();
    assert!(texts.iter().any(|text|text.starts_with("+ Long title")));
    assert!(texts.iter().any(|text|text.contains("Commit abcdef123456")));
    assert!(!texts.iter().any(|text|text.contains("Ergebnis:")||text.contains(egui_phosphor::regular::CHECK_SQUARE)));
}

#[test]
fn hierarchical_task_rows_have_equal_width_and_keep_result_at_the_same_position() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();open(&mut app,project);
    let root=app.snapshot.as_ref().unwrap().commands[0].id;
    let mut a=task(7,root);a.title=Some("A very long task title ".repeat(20));
    let b=task(8,CommandId::new());
    receive(&mut app,project,Ok(MergerView {root:Some(root),tasks:vec![a.clone(),b.clone()],..Default::default()}));
    let ctx=app.backend.context().clone();
    let render=|app:&mut App| {
        let _=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.0,480.0))),
            ..Default::default()},|ctx| {egui::CentralPanel::default().show(ctx,|ui| {show_tasks(ui,app,0,&[]);});});
        [7,8].map(|id|ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-integrator-task",project,format!("integration/{id}"))))).unwrap())
    };
    let before=render(&mut app);
    assert_eq!(before[0].width(),before[1].width());
    assert!(before[0].height()<32.0,"one transcript line, not a navigation row plus a separate result");
    assert!(before[0].bottom()<before[1].top());
    a.progress.status=IntegrationStatus::Integrated;a.title=Some("Completed".into());
    receive(&mut app,project,Ok(MergerView {root:Some(root),tasks:vec![b,a],..Default::default()}));
    let after=render(&mut app);
    assert_eq!(before,after,"completion does not reorder or resize the parent rows");
    assert!(!ctx.data(|d|d.get_temp::<bool>(egui::Id::new(("integrator-task",project,"integration/7")))).unwrap_or_default());
    let pos=after[0].center();
    for pressed in [true,false] {
        let _=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.0,480.0))),
            events:vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}],..Default::default()},|ctx|{
                egui::CentralPanel::default().show(ctx,|ui| {show_tasks(ui,&mut app,0,&[]);});
            });
    }
    assert!(ctx.data(|d|d.get_temp::<bool>(egui::Id::new(("integrator-task",project,"integration/7")))).unwrap_or_default());
}
#[test]
fn validation_steps_have_their_own_identity_and_show_real_script_output() {
    let run=factory_protocol::project_checks::Run {id:RequestId::new(),integration:7,
        project:ProjectId::new(),commit:"a".repeat(40),state:"failed".into(),runner:None,
        started_ms:15,queued_ms:Some(10),finished_ms:Some(20),exit_code:Some(1),
        log:"test unit::actual_product_contract ... FAILED".into(),engineer:None,
        next_action:"repair_product".into()};
    let step=TimelineStep::Validation(std::sync::Arc::new(run.clone()));
    assert_eq!(step.order(),(10,2,7));
    assert_eq!(step.key(),(3,run.id.to_string()));
    assert_eq!(validation_status(&run.state),crate::tr!("Fehlgeschlagen"));
    assert_eq!(validation_action(&run.next_action),crate::tr!("Integrator repariert die fehlgeschlagene Validierung"));
    assert_ne!(step.key(),TimelineStep::Progress(MergerIntegrationProgress {
        integration:7,status:IntegrationStatus::Proposed,branch:None,target_confirmed:false,
        working:false,blocker:None,delivery_reason:None,commit:None,validation_state:None}).key());
    let ctx=egui::Context::default();
    crate::app::configure_style(&ctx);
    let output=ctx.run(egui::RawInput {time:Some(0.0),..Default::default()},|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{step.show(ui);});
    });
    fn collect(shape:&egui::Shape,text:&mut Vec<String>) {
        match shape {
            egui::Shape::Text(value)=>text.push(value.galley.text().to_owned()),
            egui::Shape::Vec(values)=>for value in values {collect(value,text);},
            _=>{},
        }
    }
    let mut text=Vec::new();
    for value in &output.shapes {collect(&value.shape,&mut text);}
    assert!(text.iter().any(|text|text.contains(crate::tr!("Integrationsvalidierung"))));
    assert!(text.iter().any(|text|text.contains(crate::tr!("Fehlgeschlagen"))));
    assert!(!text.iter().any(|text|text.contains(&run.log)));
    ctx.data_mut(|d|d.insert_temp(script_dialog_id(),run.clone()));
    let app=crate::tests::fixture();
    let _=ctx.run(egui::RawInput {time:Some(1.0),..Default::default()},|ctx|show_script_dialog(ctx,&app));
    let output=ctx.run(egui::RawInput {time:Some(2.0),..Default::default()},|ctx|{
        show_script_dialog(ctx,&app);
    });
    let mut text=Vec::new();
    for value in &output.shapes {collect(&value.shape,&mut text);}
    assert!(text.iter().any(|text|text.contains(&run.log)),"{text:?}");
}
#[test]
fn long_validation_log_opens_without_a_transcript_discard_loop() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    open_validation(&mut app,project,7);
    let root=app.snapshot.as_ref().unwrap().commands[0].id;
    let run=factory_protocol::project_checks::Run {id:RequestId::new(),integration:7,
        project,commit:"a".repeat(40),state:"running".into(),runner:None,
        started_ms:10,queued_ms:None,finished_ms:None,exit_code:None,
        log:"Compiling factory-runner: checking validation output\n".repeat(4000),
        engineer:None,next_action:"running".into()};
    let run_id=run.id;
    let unrelated=factory_protocol::project_checks::Run {id:RequestId::new(),integration:8,started_ms:99,
        log:"unrelated validation".into(),..run.clone()};
    receive(&mut app,project,Ok(MergerView {root:Some(root),validations:vec![unrelated,run],..Default::default()}));
    let ctx=app.backend.context().clone();
    let mut discarded_frames=0;
    for frame in 0..24 {
        let passes=ctx.cumulative_pass_nr();
        let _=ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(820.0,720.0))),
            time:Some(frame as f64/10.0),..Default::default()
        },|ctx|app.draw_shell(ctx));
        if frame>8 && ctx.cumulative_pass_nr()>passes+1 {discarded_frames+=1;}
    }
    assert!(discarded_frames<=1,"large script output keeps discarding settled frames: {discarded_frames}");
    assert_eq!(ctx.data(|d|d.get_temp::<factory_protocol::project_checks::Run>(script_dialog_id())).map(|selected|selected.id),Some(run_id));
}

#[test]
fn integrator_cleanup_discards_cached_rows_and_rejects_late_pages() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    open(&mut app,project);
    receive(&mut app,project,Ok(MergerView {integration_events:vec![event(1,MergerIntegrationStep::Handoff)],
        ..Default::default()}));
    assert_eq!(app.tabs[0].merger_events.len(),1);
    let ctx=app.backend.context().clone();
    let order=egui::Id::new(("integrator-task-order",project));
    ctx.data_mut(|d|d.insert_temp(order,vec!["integration/5".to_string()]));
    receive(&mut app,project,Ok(MergerView {cleared_through_ms:Some(100),..Default::default()}));
    assert!(app.tabs[0].merger_events.is_empty());
    assert!(app.tabs[0].merger_git.is_empty());
    assert!(app.tabs[0].merger_tasks.is_empty());
    assert!(app.tabs[0].merger_validations.is_empty());
    assert!(app.tabs[0].merger_handoffs.is_empty());
    let output=ctx.run(egui::RawInput::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{
            show_tasks(ui,&mut app,0,&[]);
        });
    });
    assert!(ctx.data(|d|d.get_temp::<Vec<String>>(order)).unwrap().is_empty());
    assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(_))),
        "cleared history must not render stale rows or cleanup notices");
    receive(&mut app,project,Ok(MergerView {integration_events:vec![event(1,MergerIntegrationStep::Handoff)],
        ..Default::default()}));
    assert!(app.tabs[0].merger_events.is_empty());
    receive(&mut app,project,Ok(MergerView {cleared_through_ms:Some(100),
        integration_events:vec![event(2,MergerIntegrationStep::Handoff)],..Default::default()}));
    assert_eq!(app.tabs[0].merger_events.len(),1);
}

#[test]
fn merger_timeline_keeps_exact_arguments_and_ignores_late_pages() {
    assert_eq!(shell_argument("a b'c"),"'a b'\\''c'");
    assert_eq!(shell_argument("--is-ancestor"),"--is-ancestor");
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    open(&mut app,project);
    app.tabs[0].merger_git_before=Some(40);
    let entry=factory_protocol::project_sync::MergerGitOperation {
        sequence:39,batch:None,batch_failed:false,integration:Some(5),started_ms:100,finished_ms:101,directory:"/factory/repo".into(),
        arguments:vec!["merge-base".into(),"--is-ancestor".into(),"a".repeat(40),"b".repeat(40)],
        exit_code:Some(1),spawn_failed:false,
    };
    receive(&mut app,project,Ok(MergerView {git_before:Some(40),git_operations:vec![entry.clone()],..Default::default()}));
    receive(&mut app,project,Ok(MergerView {git_before:None,git_operations:vec![],..Default::default()}));
    assert_eq!(app.tabs[0].merger_git[0].sequence,39);
    assert_eq!(app.tabs[0].merger_git[0].arguments,entry.arguments);
}

fn event(sequence: u64, step: MergerIntegrationStep) -> MergerIntegrationEvent {
    MergerIntegrationEvent {sequence,integration:5,at_ms:sequence*10,step,commit:"a".repeat(40),
        branch:Some("main".into()),directory:Some("/work/main".into()),blocker:None}
}

#[test]
fn current_progress_distinguishes_running_work_from_waiting() {
    let mut progress=MergerIntegrationProgress {integration:505,status:IntegrationStatus::Conflict,
        branch:None,commit:Some("a".repeat(40)),validation_state:None,target_confirmed:false,
        working:true,blocker:None,delivery_reason:None};
    assert_eq!(progress_status(&progress),crate::tr!("Factory arbeitet am Git-Konflikt"));
    progress.working=false;
    assert_eq!(progress_status(&progress),crate::tr!("Wartet auf Bearbeitung des Git-Konflikts"));
    progress.status=IntegrationStatus::Proposed;
    progress.validation_state=Some("queued".into());
    assert_eq!(progress_status(&progress),crate::tr!("Validierung wartet auf geeigneten Projekt-Runner"));
    progress.validation_state=Some("running".into());
    assert_eq!(progress_status(&progress),crate::tr!("Validierung läuft"));
}

#[test]
fn merger_timeline_orders_factory_steps_between_native_rows_and_keeps_real_confirmation() {
    use crate::conversation::{TranscriptRow, DisplayRow};
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    open(&mut app,project);
    let command=app.tabs[0].root;
    let message=|sequence,time|TranscriptRow::Message(command,std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence,sample_revision:1,captured_unix_ms:999,
        message:serde_json::json!({"id":format!("message-{sequence}"),"type":"shell","time":{"created":time}}),
    }));
    let progress=MergerIntegrationProgress {integration:5,status:IntegrationStatus::Integrated,branch:Some("main".into()),
        target_confirmed:false,working:false,blocker:Some("target_main".into()),delivery_reason:Some("Ziel-Runner starten".into()),
        commit:None,validation_state:None};
    let staged=event(2,MergerIntegrationStep::FactoryMerged);
    let confirmed=event(4,MergerIntegrationStep::TargetConfirmed);
    receive(&mut app,project,Ok(MergerView {integration_events:vec![staged.clone()],
        integration_progress:Some(progress.clone()),..Default::default()}));
    let steps=timeline_steps(&app.tabs[0]);
    assert!(matches!(steps.as_slice(),[TimelineStep::Integration(_)]),
        "The Factory merge completes integration without any Runner checkout receipt");
    receive(&mut app,project,Ok(MergerView {integration_events:vec![confirmed,staged],
        integration_progress:Some(MergerIntegrationProgress {target_confirmed:true,..progress}),..Default::default()}));
    let rows=crate::conversation::interleave_factory_steps(vec![message(1,10),message(3,30)],timeline_steps(&app.tabs[0]));
    assert!(matches!(rows.as_slice(),[TranscriptRow::Message(..),TranscriptRow::Factory(TimelineStep::Integration(a)),
        TranscriptRow::Message(..),TranscriptRow::Factory(TimelineStep::Integration(b))] if a.sequence==2 && b.sequence==4));
    assert!(matches!(crate::conversation::display_rows(&rows,false).as_slice(),[DisplayRow::Activity(_),
        DisplayRow::Original(TranscriptRow::Factory(_)),DisplayRow::Activity(_),DisplayRow::Original(TranscriptRow::Factory(_))]));
}

#[test]
fn project_script_uses_tool_start_between_factory_events_without_duplicate_inline_output() {
    use crate::conversation::{DisplayRow,TranscriptRow};
    let command=CommandId::new();
    let entry=std::sync::Arc::new(factory_core::ArchivedMessage {sequence:8,sample_revision:1,captured_unix_ms:90,
        message:serde_json::json!({"id":"m","role":"assistant","time":{"created":10},"parts":[{
            "type":"tool","tool":"bash","state":{"status":"running","time":{"start":25},
                "input":{"command":"bash .factory/validate.sh"},"output":"long live log"}
        }]})});
    let mut steps=crate::conversation::project_script_steps(&[(command,entry.clone())]);
    assert_eq!(steps[0].order().0,25);
    steps.extend([event(3,MergerIntegrationStep::FactoryMerged),event(2,MergerIntegrationStep::Handoff)]
        .into_iter().map(|event|TimelineStep::Integration(std::sync::Arc::new(event))));
    let rows=crate::conversation::interleave_factory_steps(vec![TranscriptRow::Message(command,entry)],steps);
    let visible=crate::conversation::display_rows(&rows,false);
    assert!(visible.iter().all(|row|!matches!(row,DisplayRow::Activity(_))));
    assert!(matches!(visible.as_slice(),[DisplayRow::Original(TranscriptRow::Factory(TimelineStep::Integration(_))),
        DisplayRow::Original(TranscriptRow::Factory(TimelineStep::NativeScript(..))),
        DisplayRow::Original(TranscriptRow::Factory(TimelineStep::Integration(_)))]));
}

#[test]
fn merger_timeline_block_is_collapsed_then_shows_details_at_both_widths() {
    fn text(shape: &egui::epaint::Shape, lines: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(t)=>lines.push(t.galley.text().to_owned()),
            egui::epaint::Shape::Vec(shapes)=>shapes.iter().for_each(|s|text(s,lines)),
            _=>{},
        }
    }
    for size in [egui::vec2(520.0,400.0),egui::vec2(1440.0,900.0)] {
        let ctx=egui::Context::default();
        crate::app::configure_style(&ctx);
        let step=TimelineStep::Integration(std::sync::Arc::new(event(4,MergerIntegrationStep::TargetConfirmed)));
        let frame=|events| {
            let out=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),events,..Default::default()},|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {step.show(ui);});
            });
            let mut lines=Vec::new();
            for s in &out.shapes {text(&s.shape,&mut lines);}
            lines.join("\n")
        };
        let closed=frame(vec![]);
        assert!(closed.contains("Factory · Integration in main · Im Zielbranch bestätigt"),"{closed}");
        assert!(!closed.contains("/work/main"),"{closed}");
        let pos=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-header"))).unwrap().center();
        for pressed in [true,false] {
            frame(vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);
        }
        assert!(frame(vec![]).contains("/work/main"));
    }
}

#[test]
fn intent_git_history_row_expands_and_opens_unabridged_log() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    ctx.style_mut(|style| style.animation_time = 0.0);
    let log = "Git output\n".repeat(21) + "End of recorded output";
    let entry = factory_protocol::TaskHistoryEntry {
        sequence: 17, created_unix_ms: 5, message: "Git Merge abgeschlossen".into(),
        level: factory_protocol::TaskHistoryLevel::Success, command_id: None, factory_order: None, command_state: None,
        log: Some(log.clone()),
    };
    let time = std::cell::Cell::new(0.0);
    let draw = |events| {
        time.set(time.get() + 0.25);
        ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,
            egui::vec2(520.0, 800.0))), events, time: Some(time.get()), ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| { crate::conversation::intent_log_step(ui,&entry); });
            crate::conversation::show_transcript_dialog(ctx);
        })
    };
    let text = |output: egui::FullOutput| {
        let mut lines = Vec::new();
        for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut lines); }
        lines
    };
    let click = |widget| {
        let pos = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(widget))).unwrap().center();
        for pressed in [true, false] {
            draw(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
    };
    draw(vec![]);
    assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-factory-full-log-link"))).is_none());
    click("test-factory-step-header");
    let preview = text(draw(vec![]));
    assert!(preview.iter().any(|line| line.starts_with("Git output")));
    assert!(preview.iter().any(|line| line == crate::tr!("… Vollständiges Log anzeigen")));
    assert!(!preview.iter().any(|line| line.contains("End of recorded output")));
    assert!(!preview.iter().any(|line| line == crate::tr!("Factory-Log")));
    click("test-factory-full-log-link");
    let dialog = text(draw(vec![]));
    let header = dialog.iter().position(|line| line == crate::tr!("Factory-Log"))
        .unwrap_or_else(|| panic!("Missing Factory log dialog: {dialog:?}"));
    let title = "Git Merge abgeschlossen";
    assert!(dialog[header + 1..].iter().any(|line| line == title), "{dialog:?}");
    assert!(dialog[header + 1..].iter().any(|line| line == &log), "The dialog must render the complete log: {dialog:?}");
}

#[test]
fn integration_git_preview_links_to_the_exact_invocation_even_when_short() {
    let ctx=egui::Context::default();
    crate::app::configure_style(&ctx);
    let step=TimelineStep::Git(std::sync::Arc::new(MergerGitOperation {
        sequence:42,integration:Some(9),batch:None,batch_failed:false,started_ms:1,finished_ms:1,
        directory:"/factory".into(),arguments:vec!["git".into(),"log".into()],
        exit_code:Some(0),spawn_failed:false}));
    let draw=|events|ctx.run(egui::RawInput {events,..Default::default()},|ctx| {
        egui::CentralPanel::default().show(ctx,|ui| {step.show(ui);});
    });
    let click=|widget| {
        let pos=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(widget))).unwrap().center();
        for pressed in [true,false] {draw(vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
            pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE,
        }]);}
    };
    draw(vec![]);
    click("test-factory-step-header");
    for _ in 0..3 {draw(vec![]);}
    click("test-factory-full-log-link");
    let (sequence,title)=ctx.data(|d|d.get_temp::<(u64,String)>(egui::Id::new("merger-git-log-selected"))).unwrap();
    assert_eq!(sequence,42);
    assert!(title.contains("Git"));
}

#[test]
fn project_merger_reuses_one_named_tab_and_keeps_draft_when_native_session_changes() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0].key="RUFL".into();
    app.settings.merger_drafts.push(crate::persistence::MergerDraft {
        server:app.server.clone(),project,prompt:"Bitte Konflikt prüfen".into(),
    });
    open(&mut app,project);
    open(&mut app,project);
    assert_eq!(app.tabs.len(),1);
    assert_eq!(app.tabs[0].title,"RUFL Integrator");
    assert_eq!(app.tabs[0].merger_draft,"Bitte Konflikt prüfen");
    let first=CommandId::new();
    receive(&mut app,project,Ok(MergerView {root:Some(first),..Default::default()}));
    let second=CommandId::new();
    receive(&mut app,project,Ok(MergerView {root:Some(second),..Default::default()}));
    assert_eq!(app.tabs.len(),1);
    assert_eq!(app.tabs[0].root,second);
    assert_eq!(app.tabs[0].merger_draft,"Bitte Konflikt prüfen");
    assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()),"RUFL Integrator");
}

#[test]
fn integrator_blocker_belongs_to_a_task_without_a_detached_notice_or_composer() {
    for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,900.0)] {
        let mut app=crate::tests::fixture();
        let project=app.settings.project.unwrap();
        open(&mut app,project);
        app.tabs[0].merger_blocker=Some("model_missing".into());
        let root=app.tabs[0].root;
        let ctx=app.backend.context().clone();
        let mut output=egui::FullOutput::default();
        for _ in 0..3 {
            output=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                ..Default::default()},|ctx|app.draw_shell(ctx));
        }
        assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit",root)))).is_none());
        let mut text=Vec::new();
        for shape in &output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
        assert!(!text.iter().any(|text| text.contains("Factory-Agent") || text.contains("Factory agent")));
        assert!(text.iter().any(|text|text.contains(crate::tr!("Sync durchführen"))),"{text:?}");
        assert!(text.iter().any(|text|text.contains(blocker_label("model_missing"))),"{text:?}");
    }
}
#[test]
fn slow_merger_reads_do_not_overlap_or_repeat_the_same_error_toast() {
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities
        .push(factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY.into());
    open(&mut app,project);
    assert!(app.tabs[0].merger_reading);
    app.tabs[0].merger_poll=Instant::now()-Duration::from_secs(30);
    let before=app.tabs[0].merger_poll;
    tick(&mut app);
    open(&mut app,project);
    assert_eq!(app.tabs[0].merger_poll,before,"an in-flight read must not be queued again");
    let error=Failure {message:"Factory request timed out".into(),uncertain:false};
    receive(&mut app,project,Err(error.clone()));
    receive(&mut app,project,Err(error));
    assert!(!app.tabs[0].merger_reading);
    assert_eq!(app.action_errors.len(),1);
    assert_eq!(app.tabs[0].merger_read_error.as_deref(),Some("Factory request timed out"));
    receive(&mut app,project,Ok(MergerView::default()));
    assert!(app.tabs[0].merger_read_error.is_none());
    app.tabs[0].merger_poll=Instant::now()-Duration::from_secs(30);
    tick(&mut app);
    assert!(app.tabs[0].merger_reading);
}
