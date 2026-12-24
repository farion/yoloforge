//! One Intent document; execution sessions and native archive cursors stay separate.
use crate::{app::{App, MUTED, RED}, backend::ArchiveRead, conversation, design, model::*, model_settings::Load};
use factory_core::*;
use conversation::factory_action;
use factory_protocol::{intent_history::{Input, InputPage, ComposerMode}, TaskHistoryEntry, TaskHistoryPage};
use std::{collections::BTreeMap, sync::Arc, time::{Instant,Duration}};

#[derive(Default)]
pub(crate) struct State {
    pub commands: BTreeMap<CommandId,RunnerCommand>,
    pub inputs: BTreeMap<u64,Input>,
    events: BTreeMap<u64,TaskHistoryEntry>,
    input_read: Load<InputPage>,
    event_read: Load<TaskHistoryPage>,
    payload: Load<Ticket>,
    next_input: Option<u64>,
    next_event: Option<u64>,
    input_pages: factory_protocol::intent_history::CursorFrontier,
    event_pages: factory_protocol::intent_history::CursorFrontier,
    input_before: Option<u64>,
    event_before: Option<u64>,
    poll: Option<Instant>,
    pub jump: Option<CommandId>,
    anchor: Option<(egui::Id,f32)>,
    revision: u64,
    layout: Vec<egui::Id>,
    observed_revision: u64,
}

pub(crate) fn enabled(app:&App,index:usize)->bool {
    app.tabs[index].intent.is_some() && app.snapshot.as_deref().is_some_and(|s|
        server_supports(s,factory_protocol::intent_history::CAPABILITY))
}

enum Row {
    Order(Ticket), Section(RunnerCommand,usize), Native(conversation::TranscriptRow),
    Event(TaskHistoryEntry), Input(Input,bool), Pending(RequestId,conversation::SubmittedPrompt),
    Result(CommandId,CommandOutput,u64), Gap(RunnerCommand),
}
impl Row {
    fn key(&self)->egui::Id {
        match self {
            Self::Order(t)=>egui::Id::new(("intent-order",t.id)),
            Self::Section(c,_)=>egui::Id::new(("intent-section",c.id)),
            Self::Native(conversation::TranscriptRow::Message(_,m))=>egui::Id::new(("intent-message",m.message["id"].as_str().map(str::to_owned).unwrap_or_else(||m.sequence.to_string()))),
            Self::Native(conversation::TranscriptRow::Question(q))=>egui::Id::new(("intent-question",q.id)),
            Self::Native(row)=>egui::Id::new(row.key()),
            Self::Event(e)=>egui::Id::new(("intent-event",e.sequence)),
            Self::Input(i,_)=>egui::Id::new(("intent-input",i.request_id)),
            Self::Pending(id,_)=>egui::Id::new(("intent-input",id)),
            Self::Result(id,_,_)=>egui::Id::new(("intent-result",id)),
            Self::Gap(c)=>egui::Id::new(("intent-section",c.id)),
        }
    }
    fn show(&self,ui:&mut egui::Ui,app:&mut App) {
        ui.push_id(self.key(),|ui|{
        match self {
            Self::Order(t)=>{
                ui.strong(crate::tr!("Auftrag"));
                conversation::SubmittedPrompt::from_inputs(task_intent_source(t),&t.images,&t.files).show(ui,app,crate::app::BLUE);
            }
            Self::Section(c,n)=>{
                let status=match c.state {
                    CommandState::Pending=>crate::tr!("Wartet auf Start"),CommandState::Accepted=>crate::tr!("Arbeitet"),
                    CommandState::Succeeded=>crate::tr!("Abgeschlossen"),CommandState::Failed=>crate::tr!("Fehlgeschlagen"),
                };
                factory_action(ui,&format!("{} · {} · {} · {}",phase_label(c),n,agent_role(c),status),None);
            }
            Self::Native(row)=>{conversation::show_display_row(ui,app,&conversation::DisplayRow::Original(row),false,false);}
            Self::Event(e)=>{factory_action(ui,&e.message,e.log.as_deref());}
            Self::Input(i,show_body)=>{
                if *show_body {
                    conversation::SubmittedPrompt::from_intent_input(i)
                        .show(ui,app,crate::app::BLUE);
                }
                let status=if i.processed_unix_ms.is_some(){crate::tr!("Verarbeitet")}
                    else if i.delivered_unix_ms.is_some(){crate::tr!("Zugestellt")}else{crate::tr!("Vorgemerkt")};
                input_receipt(ui,status);
            }
            Self::Pending(_,prompt)=>{prompt.show(ui,app,conversation::PENDING_PROMPT_MARKER);}
            Self::Result(_,result,_)=>{
                factory_action(ui,&serde_json::to_string_pretty(result).unwrap_or_default(),None);
            }
            Self::Gap(c)=>{
                factory_action(ui,phase_label(c),None);
                if ui.button(crate::tr!("Abschnitt öffnen")).clicked() {
                    if let Some(index)=app.active_tab.checked_sub(1) {
                        if !app.tabs[index].loading.contains_key(&c.id) {
                            let request=app.next_request;app.next_request+=1;
                            app.tabs[index].loading.insert(c.id,(request,ArchiveRead::Latest));
                            app.backend.archive(c.id,ArchiveRead::Latest,request,false);
                        }
                    }
                }
            }
        }
        let height=conversation::line_height(ui);
        ui.add_space(height);
        });
    }
}
fn input_receipt(ui:&mut egui::Ui,status:&str) {
    let height=conversation::line_height(ui);
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(),height),
        egui::Layout::right_to_left(egui::Align::Center),|ui|{
            ui.colored_label(MUTED,status);
        });
}
fn agent_role(c:&RunnerCommand)->&str { c.agent_spec.as_ref().map(|s|s.role.as_str()).filter(|s|!s.is_empty()).unwrap_or("Implementer") }
fn phase_label(c:&RunnerCommand)->&'static str {
    match intent_run_stage(c) {
        "Implementer"=>crate::tr!("Implementierung"),"Discussion"=>crate::tr!("Diskussion"),
        "Reviewer"=>crate::tr!("Review"),"Integrator"=>"Agent Merge",
        "Git"=>"Git Merge",other=>other,
    }
}

fn assign_owners(commands:&BTreeMap<CommandId,RunnerCommand>,entries:&mut [(CommandId,Arc<ArchivedMessage>)]) {
    let boundaries=commands.values().map(|c|(agent_message_id(c.id),c.id)).collect::<BTreeMap<_,_>>();
    let mut owners=BTreeMap::new();
    for (source,message) in entries {
        let Some(command)=commands.get(source) else{continue};
        let owner=owners.entry(command.session_root()).or_insert(*source);
        if let Some(boundary)=message.message["id"].as_str().and_then(|id|boundaries.get(id)) {*owner=*boundary;}
        *source=*owner;
    }
}

pub(crate) fn show(app:&mut App,ui:&mut egui::Ui,index:usize) {
    let Some(snapshot)=app.snapshot.clone() else{return};
    let id=app.tabs[index].intent.unwrap();
    let Some(ticket)=app.ticket_for_view(&snapshot,id).cloned() else{return};
    let mut state=std::mem::take(&mut app.tabs[index].intent_history);
    state.input_read.settle(app);state.event_read.settle(app);state.payload.settle(app);
    if let Some(page)=state.input_read.value.take() {
        state.input_pages.observe(state.input_before.take(),page.next_before,page.entries.iter().map(|i|i.sequence));
        state.next_input=state.input_pages.next();
        state.inputs.extend(page.entries.into_iter().map(|v|(v.sequence,v)));
        state.revision+=1;
    }
    if let Some(page)=state.event_read.value.take() {
        state.event_pages.observe(state.event_before.take(),page.next_before,page.entries.iter().map(|i|i.sequence));
        state.next_event=state.event_pages.next();
        state.events.extend(page.entries.into_iter().map(|v|(v.sequence,v)));
        state.revision+=1;
    }
    if app.online && state.poll.is_none_or(|at|at.elapsed()>=Duration::from_secs(2)) {
        state.poll=Some(Instant::now());
        if !state.input_read.is_pending() {state.input_before=None;state.input_read.fetch(app,&format!("/v1/tasks/{id}/inputs"));}
        if !state.event_read.is_pending() {state.event_before=None;state.event_read.fetch(app,&format!("/v1/tasks/{id}/history"));}
        if state.payload.value.is_none() && !state.payload.is_pending() {state.payload.fetch(app,&format!("/v1/tasks/{id}"));}
    }
    for c in app.tabs[index].phase_commands.values() {state.commands.insert(c.id,c.clone());}
    let mut commands=state.commands.values().cloned().collect::<Vec<_>>();
    if !commands.is_empty() {app.tabs[index].awaiting_session=false;}
    commands.sort_by_key(|c|(c.created_unix_ms,c.id));
    let mut jump=None;
    ui.horizontal(|ui|{
        let menu=egui::ComboBox::from_id_salt(("intent-jump",id)).selected_text(crate::tr!("Zu Abschnitt springen"))
            .show_ui(ui,|ui|{
                for (i,c) in commands.iter().enumerate() {
                    let option=ui.selectable_label(false,format!("{} · {}",phase_label(c),i+1));
                    #[cfg(test)]
                    ui.data_mut(|d|d.insert_temp(egui::Id::new(("test-intent-section-choice",c.id)),option.rect));
                    if option.clicked() {jump=Some(c.id);}
                }
                if let Some(before)=app.intent_context_next.get(&id).copied() {
                    if ui.button(crate::tr!("Ältere Abschnitte")).clicked() && app.intent_context_pending.insert(id) {
                        app.backend.intent_context(id,Some(before));
                    }
                }
            });
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new("test-intent-jump-menu"),menu.response.rect));
        let _=menu;
        if ui.button(crate::tr!("Aktueller Schritt")).clicked() {
            jump=commands.last().map(|c|c.id);
        }
    });
    if let Some(target)=jump {
        state.jump=Some(target);
        if !app.tabs[index].initialized.contains(&target) && !app.tabs[index].loading.contains_key(&target) {
            let request=app.next_request;app.next_request+=1;
            app.tabs[index].loading.insert(target,(request,ArchiveRead::Latest));
            if state.commands.get(&target).is_some_and(|c|c.kind==CommandKind::RunAgent) {
                app.backend.archive(target,ArchiveRead::Latest,request,false);
            } else {
                app.tabs[index].loading.remove(&target);
                app.backend.session_execution(app.tabs[index].root,target);
            }
        }
    }
    let mode=factory_protocol::intent_history::composer_mode(ticket.status);
    let stable=CommandId(id.0);
    let questions=snapshot.questions.iter().filter(|q|question_blocks_prompt(q))
        .filter(|q|commands.iter().any(|c|c.id==q.command_id)||intent_clarification(q,&ticket))
        .map(|q|app.tabs[index].question_details.get(&q.id)
            .filter(|full|full.update_seq==q.update_seq && full.state==q.state).unwrap_or(q).clone())
        .collect::<Vec<_>>();
    let question=questions.iter().filter(|q|crate::dialogs::session_question_fields(q).is_some())
        .min_by_key(|q|(!needs_answer(q),q.id));
    for q in questions.iter().filter(|q|question_metadata_only(q)) {
        if !app.tabs[index].question_details_failed && app.tabs[index].question_details_loading.insert(q.id) {
            app.backend.session_questions(app.tabs[index].root,vec![q.id]);
        }
    }
    let blocked=design::offline(app.online).or((mode==ComposerMode::Locked).then_some(crate::tr!("Senden ist während Review und Integration gesperrt.")))
        .or((mode==ComposerMode::Answer && question.is_none()).then_some(crate::tr!("Antwort benötigt")));
    let panel=egui::TopBottomPanel::bottom(egui::Id::new(("intent-composer",id))).show_inside(ui,|ui|{
        let mut footer=crate::dialogs::SessionPromptFooter::default();
        if let Some(q)=question {
            let root=commands.iter().find(|c|c.id==q.command_id).map_or(stable,RunnerCommand::session_root);
            crate::dialogs::session_question_prompt(ui,app,root,q,&mut footer);
        } else if !questions.is_empty() {
            // Metadata loading and generic forms use their transcript controls.
            // Never replace a pending form with a normal prompt or a second editor.
        } else {
            let mut composer=app.session_prompts.remove(&stable).unwrap_or_else(||
                crate::dialogs::TaskDialog::intent_session(app,ticket.project_id,id));
            composer.show_session_prompt(ui,app,blocked,&mut footer);
            app.session_prompts.insert(stable,composer);
        }
        footer.ensure_visible(ui);
        footer.paint(ticket.status.pill_status()=="working");
    });
    let _=panel;
    let tab=&app.tabs[index];
    let mut entries=conversation::ordered_messages(tab.archives.iter()
        .filter(|(cmd,_)|state.commands.contains_key(cmd))
        .flat_map(|(cmd,values)|values.iter().map(move|v|(*cmd,v.clone()))),false,Some(&tab.message_positions));
    assign_owners(&state.commands,&mut entries);
    let native_positions=entries.iter().enumerate().filter_map(|(n,(cmd,m))|
        Some((m.message["id"].as_str()?.to_owned(),(*cmd,n as u64)))).collect::<BTreeMap<_,_>>();
    let oldest=commands.iter().filter(|c|tab.initialized.contains(&c.id)).map(|c|c.created_unix_ms).min().unwrap_or(u64::MAX);
    let newest=commands.iter().filter(|c|tab.initialized.contains(&c.id)).map(|c|c.created_unix_ms).max().unwrap_or(0);
    let mut rows=Vec::new();
    if app.intent_context_next.get(&id).is_none() && tab.older_archive(&snapshot).is_none() {
        if let Some(payload)=&state.payload.value {rows.push(Row::Order(payload.clone()));}
    }
    // Archive identity/position is authoritative within a native execution.
    // Only the execution envelopes and Factory events are ordered by time.
    let mut attempts=BTreeMap::new();
    for c in commands.iter().filter(|c|tab.initialized.contains(&c.id)||c.state==CommandState::Pending||c.kind!=CommandKind::RunAgent) {
        let n=attempts.entry(intent_run_stage(c)).or_insert(0);
        *n+=1;
        rows.push(Row::Section(c.clone(),*n));
        for (cmd,m) in entries.iter().filter(|(cmd,_)|*cmd==c.id) {
            rows.push(Row::Native(conversation::TranscriptRow::Message(*cmd,Arc::clone(m))));
        }
        if c.kind!=CommandKind::RunAgent {
            if let Some(result)=tab.execution_details.get(&c.id).and_then(|c|c.result.clone()) {
                rows.push(Row::Result(c.id,result,c.created_unix_ms));
            }
        }
    }
    for c in commands.iter().filter(|c|c.kind==CommandKind::RunAgent && !tab.initialized.contains(&c.id)
        && c.state!=CommandState::Pending && c.created_unix_ms>=oldest && c.created_unix_ms<=newest) {
        rows.push(Row::Gap(c.clone()));
    }
    // Add complete Factory facts, not another native-session projection.
    let event_start=if commands.is_empty() || (app.intent_context_next.get(&id).is_none() && tab.older_archive(&snapshot).is_none()) {0}else{oldest};
    for e in state.events.values().filter(|e|e.created_unix_ms>=event_start) {rows.push(Row::Event(e.clone()));}
    for input in state.inputs.values() {
        let show_body=!native_positions.contains_key(&factory_protocol::queued_prompt_message_id(input.request_id));
        rows.push(Row::Input(input.clone(),show_body));
    }
    for request in app.settings.pending.iter().filter(|r|r.server==app.server && r.path==format!("/v1/tasks/{id}/inputs")) {
        if let Ok(request_id)=serde_json::from_value::<RequestId>(request.body["request_id"].clone()) {
            if !state.inputs.values().any(|i|i.request_id==request_id) {
                if let Some(prompt)=conversation::SubmittedPrompt::from_request(&request.body) {rows.push(Row::Pending(request_id,prompt));}
            }
        }
    }
    // Stable sort leaves native order untouched within its execution.
    let envelope=|row:&Row|match row {
        Row::Order(t)=>(t.created_unix_ms,0,0),
        Row::Section(c,n)=>(c.created_unix_ms,1,*n as u64),
        Row::Native(conversation::TranscriptRow::Message(cmd,m))=>(state.commands.get(cmd).map_or(0,|c|c.created_unix_ms),2,
            native_positions.get(m.message["id"].as_str().unwrap_or_default()).map_or(m.sequence,|(_,n)|*n)*2),
        Row::Native(_)=>(u64::MAX,0,0),Row::Event(e)=>(e.created_unix_ms,3,e.sequence),
        Row::Input(i,false)=>native_positions.get(&factory_protocol::queued_prompt_message_id(i.request_id))
            .map(|(cmd,n)|(state.commands.get(cmd).map_or(0,|c|c.created_unix_ms),2,*n*2+1)).unwrap_or((i.accepted_unix_ms,4,i.sequence)),
        Row::Input(i,true)=>(i.accepted_unix_ms,4,i.sequence),
        Row::Pending(_,_) => (u64::MAX,5,0),
        Row::Result(_,_,at)=>(*at,3,0),
        Row::Gap(c)=>(c.created_unix_ms,1,0),
    };
    rows.sort_by_key(envelope);
    let follow=app.tabs[index].follow && state.jump.is_none();
    let history_changed=app.tabs[index].history_prepended;
    app.tabs[index].history_prepended=false;
    let layout=rows.iter().map(Row::key).collect::<Vec<_>>();
    let passive=ui.input(|i|i.smooth_scroll_delta==egui::Vec2::ZERO && i.raw_scroll_delta==egui::Vec2::ZERO && !i.pointer.any_down());
    let prior=if !follow && passive && (history_changed || layout!=state.layout || state.revision!=state.observed_revision) {state.anchor}else{None};
    state.layout=layout;
    state.observed_revision=state.revision;
    let target=state.jump.filter(|id|state.commands.get(id).is_some_and(|c|
        c.kind!=CommandKind::RunAgent || app.tabs[index].initialized.contains(id)))
        .map(|c|egui::Id::new(("intent-section",c)));
    let mut next_anchor=None;
    let mut jumped=false;
    let list_key=format!("intent-history/{id}");
    let mut list=app.take_list(&list_key,egui::util::hash(&state.layout));
    let selection_id=ui.make_persistent_id(("intent-selection",id));
    let mut selection=conversation::TranscriptSelection::load(ui,selection_id);
    let mut selection_delta=0.;
    let scroll=egui::ScrollArea::vertical().id_salt(("intent-document",id)).stick_to_bottom(follow)
        .animated(false).scroll_source(egui::scroll_area::ScrollSource {drag:false,..Default::default()})
        .show_viewport(ui,|ui,viewport|{
            let visible=viewport.translate(ui.max_rect().min.to_vec2());
            let (retained,delta)=conversation::TranscriptSelection::update(&mut selection,ui,visible,viewport.top());
            selection_delta=delta;
            conversation::transcript_surface(ui,visible,retained,|ui|{
            let restoration=prior.or_else(||target.map(|key|(key,0.)));
            if let Some((key,y))=restoration {
                if let Some(position)=rows.iter().position(|row|row.key()==key) {
                    let start=ui.next_widget_position().y;
                    let mut measure=ui.new_child(egui::UiBuilder::new().id_salt("intent-measure"));
                    measure.set_invisible();
                    let origin=measure.next_widget_position().y;
                    for row in &rows[..position] {row.show(&mut measure,app);}
                    let delta=visible.top()+y-(start+measure.next_widget_position().y-origin);
                    if delta.abs()>0.5 {
                        ui.scroll_with_delta_animation(egui::vec2(0.,delta),egui::style::ScrollAnimation::none());
                        ui.ctx().request_discard("preserve Intent history anchor");
                    }
                    jumped=target==Some(key);
                }
            }
            list.list.ui_custom_layout(ui,rows.len(),|ui,index|{
                let row=&rows[index];
                let top=ui.next_widget_position().y;
                let key=row.key();
                row.show(ui,app);
                let bottom=ui.next_widget_position().y;
                if next_anchor.is_none() && bottom>visible.top() && top<visible.bottom() {next_anchor=Some((key,top-visible.top()));}
                1
            });
            for q in &questions {
                let root=commands.iter().find(|c|c.id==q.command_id).map_or(stable,RunnerCommand::session_root);
                let composer=question.map(|active|(root,(active.id!=q.id)
                    .then_some(crate::tr!("Beantworte zuerst die andere offene Rückfrage."))));
                ui.push_id(("intent-answer",q.id),|ui|
                    conversation::question_with_composer(ui,q,Some(app),composer));
                let height=conversation::line_height(ui);
                ui.add_space(height);
            }
            if selection_delta!=0. {ui.scroll_with_delta(egui::vec2(0.,-selection_delta));}
            });
            viewport.top()
        });
    if jumped {state.jump=None;}
    state.anchor=next_anchor.map(|(key,y)|(key,y-(scroll.state.offset.y-scroll.inner)));
    let over=ui.ctx().pointer_hover_pos().is_some_and(|p|scroll.inner_rect.contains(p));
    if jumped {app.tabs[index].follow=false;}
    else if over && ui.input(|i|i.raw_scroll_delta.y!=0. || i.pointer.any_down()) {
        app.tabs[index].follow=scroll.state.offset.y+scroll.inner_rect.height()>=scroll.content_size.y-4.;
    }
    ui.data_mut(|d|d.insert_temp(selection_id,selection));
    app.put_list(list_key,list);
    let native_rows=rows.iter().filter_map(|row|match row {
        Row::Native(row)=>Some(row.clone()),_=>None,
    }).collect::<Vec<_>>();
    conversation::show_tool_dialog(ui.ctx(),&native_rows,app.online);
    #[cfg(test)]
    ui.data_mut(|d|d.insert_temp(egui::Id::new("test-intent-history-scroll"),(scroll.id,scroll.inner_rect,scroll.state.offset.y)));
    app.tabs[index].intent_history.commands=state.commands.clone();
    if scroll.state.offset.y<48. && ui.input(|i|i.raw_scroll_delta.y>0.) && !app.tabs[index].loading_older() {
        if app.tabs[index].older_archive(&snapshot).is_some() {app.load_older_archive(index);}
        else if let Some(before)=app.intent_context_next.get(&id).copied() {
            if app.intent_context_pending.insert(id) {app.backend.intent_context(id,Some(before));}
        }
        if let Some(before)=state.next_input.filter(|_|!state.input_read.is_pending()) {
            state.input_before=Some(before);state.input_read.fetch(app,&format!("/v1/tasks/{id}/inputs?before={before}"));
        }
        if let Some(before)=state.next_event.filter(|_|!state.event_read.is_pending()) {
            state.event_before=Some(before);state.event_read.fetch(app,&format!("/v1/tasks/{id}/history?before={before}"));
        }
    }
    for error in [&state.input_read.error,&state.event_read.error,&state.payload.error].into_iter().flatten() {ui.colored_label(RED,error);}
    app.tabs[index].intent_history=state;
    ui.ctx().request_repaint_after(Duration::from_secs(2));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
        let tab=&mut app.tabs[0];
        tab.intent_history.commands.insert(command.id,command.clone());
        tab.intent_history.poll=Some(Instant::now());
        tab.intent_history.payload.value=Some(ticket.clone());
        tab.next_poll=Instant::now()+Duration::from_secs(3600);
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
        let mut point=None;
        ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),..Default::default()},|ctx|app.draw_shell(ctx))
            .shapes.iter().for_each(|s|if let egui::Shape::Text(t)=&s.shape {
                if t.galley.text()=="shell inspect-file" {point=Some(t.pos+t.galley.size()*0.5);}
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
        let template=crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
        let (mut app,_,command)=setup();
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
        let key=format!("submitted/{:016x}",egui::util::hash((&image.mime,&image.data)));
        let ctx=app.backend.context().clone();
        let texture=ctx.load_texture("intent-image",egui::ColorImage::filled([80,60],crate::app::BLUE),Default::default());
        app.previews.insert(key.clone(),Some(Ok(texture)));
        let mut right=0.;
        let output=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,600.))),..Default::default()},|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{
                right=ui.max_rect().right();
                Row::Input(input.clone(),true).show(ui,&mut app);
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
            log:Some("Original detail".into()),command_id:None,factory_order:None};
        let ctx=app.backend.context().clone();
        let output=ctx.run(egui::RawInput::default(),|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{Row::Event(event.clone()).show(ui,&mut app);});
        });
        let mut text=vec![];
        for s in &output.shapes {crate::tests::shape_text(&s.shape,&mut text);}
        assert_eq!(text,vec![egui_phosphor::regular::FACTORY,"Aufgabe eingereiht","Original detail"]);
        assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Vec(_))));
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
    fn repeated_native_archives_keep_the_original_turn_owner_and_full_text() {
        let (app,_,root)=setup();
        let original=app.snapshot.as_ref().unwrap().commands[0].clone();
        let mut next=original.clone();
        next.id=CommandId::new();
        next.agent_spec.as_mut().unwrap().continuation=Some(SessionContinuation {root_command_id:root,previous_command_id:root});
        let commands=BTreeMap::from([(root,original),(next.id,next.clone())]);
        let mut entries=vec![(next.id,message(&agent_message_id(root),1,"Original input")),
            (next.id,message("first-answer",2,"Keep the complete first answer")),
            (next.id,message(&agent_message_id(next.id),3,"Rework input")),
            (next.id,message("second-answer",4,"Keep the complete next answer"))];
        let bodies=entries.iter().map(|(_,m)|m.message.clone()).collect::<Vec<_>>();
        assign_owners(&commands,&mut entries);
        assert_eq!(entries.iter().map(|(c,_)|*c).collect::<Vec<_>>(),vec![root,root,next.id,next.id]);
        assert_eq!(entries.iter().map(|(_,m)|m.message.clone()).collect::<Vec<_>>(),bodies);
    }

    #[test]
    fn section_menu_jumps_without_loading_intervening_native_sessions() {
        let (mut app,_,root)=setup();
        let mut target=app.tabs[0].intent_history.commands[&root].clone();
        target.id=CommandId::new();
        target.created_unix_ms=target.created_unix_ms.saturating_sub(100);
        let mut gap=target.clone();
        gap.id=CommandId::new();
        gap.created_unix_ms+=50;
        app.tabs[0].intent_history.commands.insert(target.id,target.clone());
        app.tabs[0].intent_history.commands.insert(gap.id,gap.clone());
        for _ in 0..3 {draw(&mut app,vec![]);}
        let ctx=app.backend.context().clone();
        let menu=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-jump-menu"))).unwrap();
        draw(&mut app,crate::tests::click_events(menu.center()));
        draw(&mut app,vec![]);
        let option=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-intent-section-choice",target.id)))).unwrap();
        draw(&mut app,crate::tests::click_events(option.center()));
        assert!(app.tabs[0].loading.contains_key(&target.id));
        assert!(!app.tabs[0].loading.contains_key(&gap.id));
        assert_eq!(app.tabs[0].intent_history.jump,Some(target.id));
        app.tabs[0].initialized.insert(target.id);
        app.tabs[0].loading.remove(&target.id);
        app.tabs[0].archives.insert(target.id,vec![message("target-answer",1,"Target answer")]);
        for _ in 0..5 {draw(&mut app,vec![]);}
        assert_eq!(app.tabs[0].intent_history.jump,None);
        assert!(!app.tabs[0].follow);
        assert!(!app.tabs[0].initialized.contains(&gap.id));
    }

    #[test]
    fn full_history_keeps_factory_events_before_the_first_execution() {
        let (mut app,_,root)=setup();
        let created=app.tabs[0].intent_history.commands[&root].created_unix_ms;
        app.tabs[0].intent_history.events.insert(1,TaskHistoryEntry {
            sequence:1,created_unix_ms:created.saturating_sub(1),
            message:"Factory admission before native execution".into(),
            level:factory_protocol::TaskHistoryLevel::Info,log:Some("Full original Factory detail".into()),
            command_id:None,factory_order:None,
        });
        let mut text=vec![];
        for _ in 0..4 {text=draw(&mut app,vec![]);}
        assert!(text.iter().any(|t|t=="Factory admission before native execution"));
        assert!(text.iter().any(|t|t=="Full original Factory detail"));
    }
}
