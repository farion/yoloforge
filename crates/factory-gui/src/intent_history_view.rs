//! One Intent document; execution sessions and native archive cursors stay separate.
use crate::{app::{App, MUTED, RED}, backend::ArchiveRead, conversation, design, model::*, model_settings::Load};
use factory_core::*;
use conversation::factory_action;
use factory_protocol::{intent_history::{Input, InputPage, ComposerMode}, TaskHistoryEntry, TaskHistoryPage};
use std::{collections::BTreeMap, sync::Arc};
mod initial_load;
mod sections;

pub(crate) fn receive_document(app:&mut App,id:TicketId,document:factory_protocol::desktop_reads::IntentDocument) {
    app.session_workspaces.extend(document.context.workspaces.iter().map(|(id,path)|(*id,path.clone())));
    for tab in app.tabs.iter_mut().filter(|tab|tab.intent==Some(id)) {
        let state=&mut tab.intent_history;
        state.payload.value=Some(document.payload.clone());
        state.inputs=document.inputs.entries.iter().map(|v|(v.sequence,v.clone())).collect();
        state.events=document.history.entries.iter().map(|v|(v.sequence,v.clone())).collect();
        state.inputs_loaded=true;state.events_loaded=true;
        state.next_input=None;state.next_event=None;
        state.commands.extend(document.context.commands.iter().map(|c|(c.id,c.clone())));
        state.facts_current=!state.facts_changed_during_document;
        state.facts_changed_during_document=false;
        state.revision+=1;
        tab.intent_settings.value=Some(Some(document.settings.clone()));
        for (command,window) in &document.archives {
            tab.loading.remove(command);
            tab.archive_errors.remove(command);
            tab.older_cursors.remove(command);
            tab.initialized.insert(*command);
            tab.merge_archive_window(*command,window,true);
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    transcript_cache: conversation::TranscriptCache,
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
    facts_current: bool,
    facts_changed_during_document: bool,
    pub jump: Option<CommandId>,
    anchor: Option<(egui::Id,f32)>,
    revision: u64,
    layout: Vec<egui::Id>,
    observed_revision: u64,
    native_revision: u64,
    inputs_loaded: bool,
    events_loaded: bool,
    pub(crate) presented: bool,
    prepared_layout: Option<u64>,
}

pub(crate) fn enabled(app:&App,index:usize)->bool {
    app.tabs[index].intent.is_some() && app.snapshot.as_deref().is_some_and(|s|
        server_supports(s,factory_protocol::intent_history::CAPABILITY))
}

pub(crate) fn changed(app:&mut App,event:Option<&factory_protocol::FactoryEvent>) {
    if event.is_some_and(|event|!crate::tab_activity::event_relevant(&event.kind)) {return;}
    for tab in &mut app.tabs {
        let Some(intent)=tab.intent else {continue;};
        if event.is_none_or(|event|event.aggregate_id==intent.to_string()
            || event.payload["ticket_id"]==intent.to_string()
            || event.payload["root_command_id"]==tab.root.to_string()
            || tab.intent_history.commands.keys().any(|id|event.aggregate_id==id.to_string())) {
            tab.intent_history.facts_current=false;
            if !tab.intent_history.inputs_loaded || !tab.intent_history.events_loaded {
                tab.intent_history.facts_changed_during_document=true;
            }
        }
    }
}

enum Row {
    Order(Ticket), Settings(Ticket), Section(RunnerCommand,usize), Native(conversation::TranscriptRow),
    Event(TaskHistoryEntry), Input(Input,bool), Pending(u64,conversation::SubmittedPrompt,egui::Color32),
    Result(CommandId,CommandOutput,u64),
}
impl Row {
    fn key(&self)->egui::Id {
        match self {
            Self::Order(t)=>egui::Id::new(("intent-order",t.id)),
            Self::Settings(t)=>egui::Id::new(("intent-settings",t.id)),
            Self::Section(c,_)=>egui::Id::new(("intent-section",c.id)),
            Self::Native(conversation::TranscriptRow::Message(_,m))=>native_key(m),
            Self::Native(conversation::TranscriptRow::Question(q))=>egui::Id::new(("intent-question",q.id)),
            Self::Native(row)=>egui::Id::new(row.key()),
            Self::Event(e)=>egui::Id::new(("intent-event",e.sequence)),
            Self::Input(i,false)=>egui::Id::new(("intent-receipt",i.request_id)),
            Self::Input(i,true)=>egui::Id::new(("intent-input",i.request_id)),
            Self::Pending(id,prompt,_)=>prompt.native_message_id.as_deref()
                .and_then(|message|message.strip_prefix("msg_factory_queue_"))
                .and_then(|request|request.parse::<RequestId>().ok())
                .map(|request|egui::Id::new(("intent-input",request)))
                .unwrap_or_else(||egui::Id::new(("intent-submitted",id))),
            Self::Result(id,_,_)=>egui::Id::new(("intent-result",id)),
        }
    }
    fn show(&self,ui:&mut egui::Ui,app:&mut App,index:usize) {
        ui.push_id(self.key(),|ui|{
        match self {
            Self::Order(t)=>{
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(),0.0),
                    egui::Layout::left_to_right(egui::Align::Center),|ui|{
                    ui.label(egui_phosphor::regular::USER);
                    ui.strong(crate::tr!("Auftrag"));
                });
                ui.add_space(conversation::line_height(ui));
                conversation::SubmittedPrompt::from_inputs(task_intent_source(t),&t.images,&t.files)
                    .with_image_namespace(("intent-order",t.id,t.revision.0)).show(ui,app,crate::app::BLUE);
            }
            Self::Settings(t)=>crate::intent_details_view::settings(ui,app,index,t),
            Self::Section(c,n)=>{sections::show(ui,c,*n);}
            Self::Native(_)=>unreachable!("native spans use the shared OpenCode display projection"),
            Self::Event(e)=>{
                let color=match e.level {
                    factory_protocol::TaskHistoryLevel::Error=>crate::app::RED,
                     factory_protocol::TaskHistoryLevel::Warning=>crate::app::AMBER,
                     factory_protocol::TaskHistoryLevel::UserAction=>crate::app::PURPLE,
                    _=>crate::app::PETROL,
                };
                conversation::factory_action_colored(ui,crate::i18n::label(&e.message),e.log.as_deref(),color);
            }
            Self::Input(i,show_body)=>{
                if *show_body {
                    conversation::SubmittedPrompt::from_intent_input(i)
                        .show(ui,app,crate::app::BLUE);
                }
                let status=if i.processed_unix_ms.is_some(){crate::tr!("Verarbeitet")}
                    else if i.delivered_unix_ms.is_some(){crate::tr!("Zugestellt")}else{crate::tr!("Vorgemerkt")};
                input_receipt(ui,status);
            }
            Self::Pending(_,prompt,color)=>{prompt.show(ui,app,*color);}
            Self::Result(_,result,_)=>{
                factory_action(ui,&serde_json::to_string_pretty(result).unwrap_or_default(),None);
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

fn native_key(m:&ArchivedMessage)->egui::Id {
    let id=m.message["id"].as_str().unwrap_or_default();
    if let Some(request)=id.strip_prefix("msg_factory_queue_").and_then(|id|id.parse::<RequestId>().ok()) {
        return egui::Id::new(("intent-input",request));
    }
    egui::Id::new(("intent-message",if id.is_empty(){m.sequence.to_string()}else{id.to_owned()}))
}

enum DocumentRow<'a> { Fact(&'a Row), Native(conversation::DisplayRow<'a>) }
impl DocumentRow<'_> {
    fn contains_anchor(&self,key:egui::Id)->bool {
        self.key()==key || matches!(self,Self::Native(row) if row.contains_anchor(key,false))
    }
    fn anchor(&self,ui:&egui::Ui,top:f32,visible:egui::Rect)->(egui::Id,f32) {
        match self {
            Self::Native(row)=>conversation::history_row_anchor(ui,row,false,top,visible),
            Self::Fact(_)=>(self.key(),top-visible.top()),
        }
    }
    fn key(&self)->egui::Id {match self {
        Self::Fact(row)=>row.key(),
        Self::Native(conversation::DisplayRow::Original(conversation::TranscriptRow::Message(_,m)))=>native_key(m),
        Self::Native(row)=>row.anchor_key(false),
    }}
    fn show(&self,ui:&mut egui::Ui,app:&mut App,index:usize) {match self {
        Self::Fact(row)=>row.show(ui,app,index),
        Self::Native(row)=>{ui.push_id(self.key(),|ui|{
            conversation::show_display_row(ui,app,row,false,false);
            let height=conversation::line_height(ui);
            ui.add_space(height);
        });}
    }}
}

/// Project the whole native history once. Explicit external boundaries flush
/// groups but preserve shared turn lifetimes and background-shell resolution.
fn document_rows<'a>(rows:&'a [Row],native:&'a [conversation::TranscriptRow],snapshot:&factory_protocol::Snapshot)->Vec<DocumentRow<'a>> {
    let mut boundaries=std::collections::BTreeSet::new();
    let mut positions=std::collections::HashMap::new();
    let mut count=0;
    let mut result=Vec::new();
    for (index,row) in rows.iter().enumerate() {
        if let Row::Native(row)=row {
            positions.insert(conversation::DisplayRow::Original(row).anchor_key(false),index);
            count+=1;
        } else {
            boundaries.insert(count);
            result.push((index,DocumentRow::Fact(row)));
        }
    }
    result.extend(conversation::display_rows_with_execution_boundaries(native,false,Some(snapshot),&boundaries).into_iter()
        .map(|row|(positions[&row.source_key()],DocumentRow::Native(row))));
    result.sort_by_key(|(index,_)|*index);
    result.into_iter().map(|(_,row)|row).collect()
}

fn merge_rows(mut native:Vec<conversation::TranscriptRow>,mut facts:Vec<Row>)->Vec<Row> {
    // Lifecycle completion is the response footer, not a second result below
    // it. Keep failures/details and commands without a renderable answer.
    facts.retain(|row| {
        let Row::Event(event)=row else {return true;};
        if event.command_state!=Some(CommandState::Succeeded) || event.log.is_some() {return true;}
        !native.iter_mut().rev().find_map(|row|match row {
            conversation::TranscriptRow::Message(id,message) if Some(*id)==event.command_id
                && matches!(message.message["type"].as_str().or(message.message["role"].as_str()),
                    Some("assistant"|"user")) =>
                Some(conversation::command_completion_footer(message)),
            _=>None,
        }).unwrap_or(false)
    });
    // Separately loaded questions can precede every loaded message. They own
    // their clock and command scope; inheriting zero puts startup facts after them.
    let times=native.iter().scan(0,|at,row|{
        match row {
            conversation::TranscriptRow::Message(_,m)=>{
                // A response's result exists at completion, not when its
                // empty assistant envelope was created. Only select fact gaps;
                // the authoritative native sequence remains untouched.
                let value=&m.message;
                let assistant=value["type"].as_str().or(value["role"].as_str())
                    .or(value["info"]["role"].as_str())==Some("assistant");
                *at=assistant.then(||value["time"]["completed"].as_u64()
                    .or_else(||value["info"]["time"]["completed"].as_u64()))
                    .flatten().filter(|at|*at>0)
                    .unwrap_or_else(||conversation::automation_message_time(m));
                Some(*at)
            }
            conversation::TranscriptRow::Question(q)=>Some(q.observed_unix_ms.unwrap_or(*at)),
            conversation::TranscriptRow::Factory(_)=>Some(*at),
        }
    }).collect::<Vec<_>>();
    let bounds=|command:CommandId| {
        let mut positions=native.iter().enumerate().filter_map(|(n,row)| {
            let owner=match row {
                conversation::TranscriptRow::Message(id,_)=>Some(*id),
                conversation::TranscriptRow::Question(q)=>Some(q.command_id),
                conversation::TranscriptRow::Factory(_)=>None,
            };
            (owner==Some(command)).then_some(n)
        });
        positions.next().map(|first|first..positions.last().unwrap_or(first)+1)
    };
    let ids=native.iter().enumerate().filter_map(|(n,row)|match row {
        conversation::TranscriptRow::Message(_,m)=>Some((m.message["id"].as_str()?.to_owned(),n)),_=>None,
    }).collect::<BTreeMap<_,_>>();
    let mut gaps=BTreeMap::<usize,Vec<((u64,u8,u64),Row)>>::new();
    for row in facts {
        let (at,kind,sequence,command)=match &row {
            Row::Order(t)=>(t.created_unix_ms,0,0,None),
            Row::Settings(t)=>(t.created_unix_ms,0,1,None),
            Row::Section(c,n)=>(c.created_unix_ms,1,*n as u64,Some(c.id)),
            Row::Event(e)=>(e.created_unix_ms,2,e.sequence,e.command_id),
            Row::Input(i,_)=>(i.delivered_unix_ms.unwrap_or(i.accepted_unix_ms),3,i.sequence,i.command_id),
            Row::Result(id,_,at)=>(*at,4,0,Some(*id)),
            Row::Pending(_,_,_) =>(u64::MAX,5,0,None),
            Row::Native(_)=>unreachable!(),
        };
        let scope=command.and_then(bounds).unwrap_or(0..native.len());
        let slot=match &row {
            Row::Order(_)|Row::Settings(_)=>0,
            Row::Section(c,_)=>bounds(c.id).map(|r|r.start).unwrap_or_else(||factory_protocol::intent_history::causal_slot(&times,scope,at)),
            // A late completion can belong after the next role's start. Keep
            // its lower causal bound, but do not clamp it to its own run's end.
            Row::Event(e) if matches!(e.command_state,Some(CommandState::Pending|CommandState::Accepted))
                && command.and_then(bounds).is_some()=>scope.start,
            Row::Event(_)=>factory_protocol::intent_history::causal_slot(&times,scope.start..native.len(),at),
            Row::Input(i,false)=>ids.get(&factory_protocol::queued_prompt_message_id(i.request_id)).map(|n|n+1)
                .unwrap_or_else(||factory_protocol::intent_history::causal_slot(&times,scope,at)),
            Row::Input(i,true)=>{
                let id=factory_protocol::queued_prompt_message_id(i.request_id);
                native.iter().position(|row|matches!(row,conversation::TranscriptRow::Message(_,m)
                    if m.message["parentID"]==id || m.message["info"]["parentID"]==id))
                    .unwrap_or_else(||factory_protocol::intent_history::causal_slot(&times,scope,at))
            }
            Row::Result(id,_,_)=>bounds(*id).map(|r|r.end).unwrap_or_else(||factory_protocol::intent_history::causal_slot(&times,scope,at)),
            _=>factory_protocol::intent_history::causal_slot(&times,scope,at),
        };
        gaps.entry(slot).or_default().push(((at,kind,sequence),row));
    }
    let mut result=Vec::new();
    for (n,row) in native.into_iter().map(Some).chain(std::iter::once(None)).enumerate() {
        if let Some(mut facts)=gaps.remove(&n) {
            facts.sort_by_key(|(key,_)|*key);
            result.extend(facts.into_iter().map(|(_,row)|row));
        }
        if let Some(row)=row {result.push(Row::Native(row));}
    }
    let mut attempts=BTreeMap::new();
    for row in &mut result {
        if let Row::Section(command,number)=row {
            let count=attempts.entry(intent_run_stage(command)).or_insert(0);
            *count+=1;
            *number=*count;
        }
    }
    result
}
fn order_runs(commands:&BTreeMap<CommandId,RunnerCommand>,entries:&mut [(CommandId,Arc<ArchivedMessage>)]) {
    let boundaries=commands.values().map(|c|(agent_message_id(c.id),c.id)).collect::<BTreeMap<_,_>>();
    let mut owners=BTreeMap::new();
    for (source,message) in entries.iter_mut() {
        let Some(command)=commands.get(source) else{continue};
        let owner=owners.entry(command.session_root()).or_insert(*source);
        if let Some(boundary)=message.message["id"].as_str().and_then(|id|boundaries.get(id)) {*owner=*boundary;}
        *source=*owner;
    }
    // Archive positions group entire sessions by root. A continuation can run
    // after another role, so first resolve native prompt boundaries, then place
    // each execution in Factory order. Stable sorting preserves native order
    // within a run, including revisions and messages with unreliable clocks.
    entries.sort_by_key(|(id,_)| (commands.get(id).map_or(0,|c|c.created_unix_ms),*id));
}

pub(crate) fn navigation(app:&mut App,_ui:&mut egui::Ui,index:usize,menu:&egui::Response) {
    let mut commands=app.tabs[index].intent_history.commands.values().cloned().collect::<Vec<_>>();
    for command in app.tabs[index].phase_commands.values() {
        if !commands.iter().any(|c|c.id==command.id) {commands.push(command.clone());}
    }
    commands.sort_by_key(|c|(c.created_unix_ms,c.id));
    let mut jump=None;
    egui::Popup::menu(menu).show(|ui|{
        for (i,c) in commands.iter().enumerate() {
            let number=commands[..=i].iter().filter(|previous|intent_run_stage(previous)==intent_run_stage(c)).count();
            let option=ui.selectable_label(false,sections::label(c,number));
            #[cfg(test)]
            ui.data_mut(|d|d.insert_temp(egui::Id::new(("test-intent-section-choice",c.id)),option.rect));
            if option.clicked() {jump=Some(c.id);ui.close();}
        }
    });
    #[cfg(test)]
    _ui.data_mut(|d|{
        d.insert_temp(egui::Id::new("test-intent-jump-menu"),menu.rect);
    });
    if let Some(jump)=jump {app.tabs[index].intent_history.jump=Some(jump);}
}

pub(crate) fn question_for_composer<'a>(questions:impl Iterator<Item=&'a Question>)->Option<&'a Question> {
    questions.filter(|q|question_blocks_prompt(q)).min_by_key(|q|(!needs_answer(q),q.id))
}

pub(crate) fn show(app:&mut App,ui:&mut egui::Ui,index:usize) {
    let Some(snapshot)=app.snapshot.clone() else{return};
    let id=app.tabs[index].intent.unwrap();
    let Some(ticket)=app.ticket_for_view(&snapshot,id).cloned() else{
        if app.intent_context_errors.contains_key(&id) {crate::intent_details_view::context_read(ui,app,id);}
        else {crate::skeleton::show(ui,crate::skeleton::Kind::Conversation);}
        return;
    };
    let mut state=std::mem::take(&mut app.tabs[index].intent_history);
    state.input_read.settle(app);state.event_read.settle(app);state.payload.settle(app);
    if let Some(page)=state.input_read.value.take() {
        state.inputs_loaded=true;
        state.input_pages.observe(state.input_before.take(),page.next_before,page.entries.iter().map(|i|i.sequence));
        state.next_input=state.input_pages.next();
        if initial_load::merge_page(&mut state.inputs,page.entries.into_iter().map(|v|(v.sequence,v))) {state.revision+=1;}
    }
    if let Some(page)=state.event_read.value.take() {
        state.events_loaded=true;
        state.event_pages.observe(state.event_before.take(),page.next_before,page.entries.iter().map(|i|i.sequence));
        state.next_event=state.event_pages.next();
        if initial_load::merge_page(&mut state.events,page.entries.into_iter().map(|v|(v.sequence,v))) {state.revision+=1;}
    }
    if app.online {
        if let Some(before)=state.next_input.filter(|_|!state.input_read.is_pending() && state.input_read.error.is_none()) {
            state.input_before=Some(before);state.input_read.fetch(app,&format!("/v1/tasks/{id}/inputs?before={before}"));
        }
        if let Some(before)=state.next_event.filter(|_|!state.event_read.is_pending() && state.event_read.error.is_none()) {
            state.event_before=Some(before);state.event_read.fetch(app,&format!("/v1/tasks/{id}/history?before={before}"));
        }
    }
    if app.online && app.indexed_contexts.contains(&id) && state.next_input.is_none() && state.next_event.is_none()
        && !state.facts_current && !state.input_read.is_pending() && !state.event_read.is_pending() {
        state.facts_current=true;
        if !state.input_read.is_pending() {state.input_before=None;state.input_read.fetch(app,&format!("/v1/tasks/{id}/inputs"));}
        if !state.event_read.is_pending() {state.event_before=None;state.event_read.fetch(app,&format!("/v1/tasks/{id}/history"));}
        if state.payload.value.as_ref().is_none_or(|p|p.revision.0<ticket.revision.0) && !state.payload.is_pending() {
            state.payload.fetch(app,&format!("/v1/tasks/{id}"));
        }
    }
    for c in app.tabs[index].phase_commands.values() {state.commands.insert(c.id,c.clone());}
    if !state.presented {crate::intent_details_view::load_settings(app,index,&ticket);}
    if !state.presented && !initial_load::ready(app,index,&state) {
        state.prepared_layout=None;
        initial_load::show_loading(ui,app,index,&mut state);
        app.tabs[index].intent_history=state;
        return;
    }
    let preparing=!state.presented;
    let loading_rect=ui.available_rect_before_wrap();
    if preparing {crate::skeleton::paint(ui,loading_rect,crate::skeleton::Kind::Conversation);}
    let mut body=ui.new_child(egui::UiBuilder::new().id_salt("intent-ready").max_rect(loading_rect));
    if preparing {body.set_invisible();}
    let ui=&mut body;
    let mut commands=state.commands.values().cloned().collect::<Vec<_>>();
    if !commands.is_empty() {app.tabs[index].awaiting_session=false;}
    commands.sort_by_key(|c|(c.created_unix_ms,c.id));
    let mode=factory_protocol::intent_history::composer_mode(ticket.status);
    let stable=CommandId(id.0);
    let questions=snapshot.questions.iter().filter(|q|question_blocks_prompt(q))
        .filter(|q|commands.iter().any(|c|c.id==q.command_id && q.session_id==c.session_id())||intent_clarification(q,&ticket))
        .map(|q|app.tabs[index].question_details.get(&q.id)
            .filter(|full|full.update_seq==q.update_seq && full.state==q.state).unwrap_or(q).clone())
        .collect::<Vec<_>>();
    let question=question_for_composer(questions.iter().filter(|q|
        question_metadata_only(q) || crate::dialogs::session_question_fields(q).is_some()));
    for q in questions.iter().filter(|q|question_metadata_only(q)) {
        app.load_question_details_for_tab(index,q,false);
    }
    let blocked=design::offline(app.online).or((mode==ComposerMode::Locked).then_some(crate::tr!("Senden ist während Review und Integration gesperrt.")))
        .or((mode==ComposerMode::Answer && question.is_none()).then_some(crate::tr!("Antwort benötigt")));
    let panel=design::session_prompt_panel(egui::Id::new(("intent-composer",id))).show_inside(ui,|ui|{
        let current=crate::tab_activity::current_run(&snapshot,&ticket).or_else(||
            ticket.execution_command.and_then(|id|snapshot.commands.iter().find(|c|c.id==id)
                .or_else(||state.commands.get(&id))));
        let mut footer=crate::dialogs::SessionPromptFooter::default();
        footer.navigation_root=app.navigation_command(index);
        footer.details=app.session_execution_details(current,None,ticket.project_id);
        footer.status=Some(current.filter(|c| !review_snapshot_retry_pending(c))
            .map(|c|(session_status(&snapshot,c).into(),crate::views::pill_status_color(session_status(&snapshot,c))))
            .unwrap_or_else(||(task_display_status(&snapshot,&ticket).into(),crate::views::intent_wait_color(ticket.status,ticket.state_changed_unix_ms))));
        if let Some(command)=current.filter(|c|c.state==CommandState::Accepted
            && !app.session_prompt_pending(index) && app.session_turn_has_ended(index,c,true)
            && c.agent_progress.as_ref().is_none_or(|p|p.phase!=AgentPhase::Finalizing)
            && !snapshot.questions.iter().any(|q|q.command_id==c.id && question_blocks_prompt(q))) {
            use factory_protocol::desktop_reads::TabSessionStatus;
            let outcome=app.tabs[index].archives.get(&command.id).and_then(|entries|
                conversation::current_turn_outcome(entries,Some(&app.tabs[index].message_positions)));
            let status=crate::tab_activity::session_status(match outcome {
                Some("failed"|"error")=>TabSessionStatus::Failed,
                Some("interrupted")=>TabSessionStatus::Paused,_=>TabSessionStatus::Done,
            },app.online);
            footer.status=status.label.map(|label|(label,status.color));
        }
        if app.session_prompt_transferring(index) {
            footer.status = Some((crate::tr!("Nachricht wird übertragen …").into(), crate::app::BLUE));
        }
        crate::runner_status::Offline::intent(&snapshot, &ticket).footer(&mut footer);
        if let Some(q)=question {
            if question_metadata_only(q) {
                if app.tabs[index].question_details_failed {
                    ui.colored_label(RED,crate::tr!("Frage konnte nicht geladen werden. Bitte erneut versuchen."));
                    let retry=design::button(ui,egui::Button::new(crate::tr!("Erneut versuchen")),design::offline(app.online));
                    #[cfg(test)]
                    ui.data_mut(|d|d.insert_temp(egui::Id::new(("test-intent-question-retry",q.id)),retry.rect));
                    if retry.clicked() {
                        app.load_question_details_for_tab(index,q,true);
                    }
                } else {ui.spinner();}
            } else {
                let root=commands.iter().find(|c|c.id==q.command_id).map_or(stable,RunnerCommand::session_root);
                crate::dialogs::session_question_prompt(ui,app,root,q,&mut footer);
            }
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
        let active=app.online && app.session_working_for(index,snapshot.questions.iter()
            .filter(|q|question_blocks_prompt(q) && current.is_some_and(|c|q.command_id==c.id)),current);
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new("test-intent-footer-active"),active));
        footer.paint(active);
    });
    #[cfg(test)]
    ui.data_mut(|d|d.insert_temp(egui::Id::new("test-intent-composer-panel"),panel.response.rect));
    let _=panel;
    let submitted = app.submitted_session_prompts(index);
    let tab=&app.tabs[index];
    let archives=tab.archives.iter()
        .filter(|(cmd,_)|state.commands.contains_key(cmd))
        .flat_map(|(cmd,values)|values.iter().map(move|v|(*cmd,v.clone()))).collect::<Vec<_>>();
    let sources=state.commands.keys().copied().collect();
    let prepared=state.transcript_cache.prepare(Some(&snapshot),archives.clone(),&tab.message_positions,
        &tab.question_details,(tab.root,None,Some(id),false),||{
            let mut entries=conversation::ordered_messages(archives.into_iter(),false,Some(&tab.message_positions));
            order_runs(&state.commands,&mut entries);
            conversation::fold_turn_outcomes(&mut entries);
            conversation::transcript_rows_for_sources(entries,Some(&snapshot),tab.root,None,
                &tab.question_details,Some(&sources))
        });
    let native_positions=prepared.iter().enumerate().filter_map(|(n,row)|{
        let conversation::TranscriptRow::Message(cmd,m)=row else{return None;};
        Some((m.message["id"].as_str()?.to_owned(),(*cmd,n as u64)))
    }).collect::<BTreeMap<_,_>>();
    let oldest=commands.iter().filter(|c|tab.initialized.contains(&c.id)).map(|c|c.created_unix_ms).min().unwrap_or(u64::MAX);
    let mut rows=Vec::new();
    if let Some(payload)=&state.payload.value {rows.push(Row::Order(payload.clone()));}
    rows.push(Row::Settings(ticket.clone()));
    let event_start=if commands.is_empty() || (app.intent_context_next.get(&id).is_none() && tab.older_archive(&snapshot).is_none()) {0}else{oldest};
    let visible_events=state.events.values().filter(|e|e.created_unix_ms>=event_start);
    // Archive identity/position is authoritative within a native execution.
    // Only the execution envelopes and Factory events are ordered by time.
    for c in &commands {
        // A role boundary belongs to execution metadata, not to the archive
        // window. Older status events must retain their section before its
        // native messages have been opened.
        rows.push(Row::Section(c.clone(),0));
        if c.kind!=CommandKind::RunAgent {
            if let Some(result)=tab.execution_details.get(&c.id).and_then(|c|c.result.clone()).or_else(||c.result.clone()) {
                if factory_protocol::intent_history::workspace_error_shown(visible_events.clone(), c.id, &result) {
                    continue;
                }
                let at=factory_protocol::intent_history::completion_time(state.events.values(),c.id,c.state)
                    .or_else(||commands.iter().skip_while(|next|next.id!=c.id).nth(1).map(|next|next.created_unix_ms))
                    .unwrap_or(u64::MAX);
                rows.push(Row::Result(c.id,result,at));
            }
        }
    }
    // Add complete Factory facts, not another native-session projection.
    for e in visible_events {
        let mut event=e.clone();
        event.message=sections::event_message(e,&state.commands);
        rows.push(Row::Event(event));
    }
    for input in state.inputs.values() {
        let show_body=!native_positions.contains_key(&factory_protocol::queued_prompt_message_id(input.request_id));
        rows.push(Row::Input(input.clone(),show_body));
    }
    for (request, (prompt, color)) in submitted {
        if prompt.native_message_id.as_ref().is_some_and(|message|
            native_positions.contains_key(message) || state.inputs.values().any(|input|
                factory_protocol::queued_prompt_message_id(input.request_id) == *message)) { continue; }
        rows.push(Row::Pending(request, prompt, color));
    }
    let mut native=prepared.as_ref().clone();
    // Open questions use the shared controls below the history, not a second
    // inline editor at their archived position. Keep the native tool call.
    native.retain(|row|!matches!(row,conversation::TranscriptRow::Question(q)
        if questions.iter().any(|open|open.id==q.id) || state.commands.get(&q.command_id).is_some_and(|c|q.session_id!=c.session_id())));
    let rows=merge_rows(native,rows);
    let native=rows.iter().filter_map(|row|if let Row::Native(row)=row {Some(row.clone())}else{None}).collect::<Vec<_>>();
    // Archive identity anchors the reader; revisions invalidate measured row
    // heights independently. A streaming revision must not create a new row.
    let native_revision=egui::util::hash(&native.iter().map(|row|match row {
        conversation::TranscriptRow::Message(_,message)=>(0,message.sequence,message.sample_revision),
        conversation::TranscriptRow::Question(question)=>(1,question.update_seq.0,0),
        conversation::TranscriptRow::Factory(_)=>(2,0,0),
    }).collect::<Vec<_>>());
    let rows=document_rows(&rows,&native,&snapshot);
    let jump_to_end=std::mem::take(&mut app.tabs[index].scroll_to_end);
    if jump_to_end {state.jump=None;state.anchor=None;app.tabs[index].follow=true;}
    let follow=(preparing || app.tabs[index].follow) && state.jump.is_none();
    let history_changed=app.tabs[index].history_prepended;
    app.tabs[index].history_prepended=false;
    let layout=rows.iter().map(DocumentRow::key).collect::<Vec<_>>();
    let passive=ui.input(|i|i.smooth_scroll_delta==egui::Vec2::ZERO && i.raw_scroll_delta==egui::Vec2::ZERO && !i.pointer.any_down());
    let prior=if !follow && passive && (history_changed || layout!=state.layout || state.revision!=state.observed_revision
        || native_revision!=state.native_revision) {state.anchor}else{None};
    state.layout=layout;
    state.observed_revision=state.revision;
    state.native_revision=native_revision;
    let target=state.jump.filter(|id|state.commands.get(id).is_some_and(|c|
        c.kind!=CommandKind::RunAgent || app.tabs[index].initialized.contains(id)))
        .map(|c|egui::Id::new(("intent-section",c)));
    let mut next_anchor=None;
    let mut jumped=false;
    let mut measured_to_end=false;
    let list_key=format!("intent-history/{id}");
    let mut list=app.take_list(&list_key,egui::util::hash(&(&state.layout,state.revision,state.native_revision)));
    let selection_id=ui.make_persistent_id(("intent-selection",id));
    let mut selection=conversation::TranscriptSelection::load(ui,selection_id);
    let mut selection_delta=0.;
    // Keep virtual row measurements stable when the scrollbar appears.
    let scrollbar=&mut ui.style_mut().spacing.scroll;
    scrollbar.floating=true;
    scrollbar.floating_allocated_width=0.;
    scrollbar.floating_width=scrollbar.bar_width;
    scrollbar.dormant_handle_opacity=scrollbar.active_handle_opacity;
    let scroll=conversation::transcript_scroll_area().id_salt(("intent-document",id)).stick_to_bottom(follow)
        .animated(false).scroll_source(egui::scroll_area::ScrollSource {drag:false,..Default::default()})
        .show_viewport(ui,|ui,viewport|{
            let visible=viewport.translate(ui.max_rect().min.to_vec2());
            let (retained,delta)=conversation::TranscriptSelection::update(&mut selection,ui,visible,viewport.top());
            selection_delta=delta;
            conversation::transcript_surface(ui,visible,retained,|ui|{
            crate::intent_details_view::problems(ui,app,&snapshot,&ticket);
            for loading in [
                state.payload.value.is_none() && state.payload.is_pending(),
                !state.inputs_loaded && state.input_read.is_pending(),
                !state.events_loaded && state.event_read.is_pending(),
            ] {
                if loading {crate::skeleton::tail(ui,crate::skeleton::Kind::History);}
            }
            for (part,error) in [state.input_read.error.clone(),state.event_read.error.clone(),state.payload.error.clone()]
                .into_iter().enumerate().filter_map(|(part,error)|error.map(|error|(part,error))) {
                ui.push_id(("intent-read-error",part),|ui|{
                    conversation::factory_error(ui,&error);
                    if design::button(ui,egui::Button::new(crate::tr!("Erneut versuchen")),design::offline(app.online)).clicked() {
                        match part {
                            0=>{state.input_before=None;state.input_read.fetch(app,&format!("/v1/tasks/{id}/inputs"));}
                            1=>{state.event_before=None;state.event_read.fetch(app,&format!("/v1/tasks/{id}/history"));}
                            _=>state.payload.fetch(app,&format!("/v1/tasks/{id}")),
                        }
                    }
                });
            }
            for (command,error) in app.tabs[index].archive_errors.clone() {
                ui.push_id(("intent-archive-error",command),|ui|{
                    conversation::factory_error(ui,&error);
                    let retry=design::button(ui,egui::Button::new(crate::tr!("Erneut versuchen")),
                        design::offline(app.online).or(design::pending(app.tabs[index].loading.contains_key(&command))));
                    #[cfg(test)]
                    ui.data_mut(|d|d.insert_temp(egui::Id::new(("test-intent-archive-retry",command)),retry.rect));
                    if retry.clicked() {
                        let request=app.next_request;app.next_request+=1;
                        let mode=app.tabs[index].cursors.get(&command).copied().map_or(ArchiveRead::Latest,ArchiveRead::Newer);
                        app.tabs[index].loading.insert(command,(request,mode));
                        app.backend.archive(command,mode,request,false);
                    }
                });
            }
            let restoration=prior.or_else(||target.map(|key|(key,0.)));
            if let Some((key,y))=restoration {
                if let Some(position)=rows.iter().position(|row|row.contains_anchor(key)) {
                    let start=ui.next_widget_position().y;
                    let mut measure=ui.new_child(egui::UiBuilder::new().id_salt("intent-measure"));
                    measure.set_invisible();
                    let origin=measure.next_widget_position().y;
                    for row in &rows[..position] {row.show(&mut measure,app,index);}
                    let mut anchor_top=start+measure.next_widget_position().y-origin;
                    if let DocumentRow::Native(row)=&rows[position] {
                        if row.anchor_key(false)!=key {
                            rows[position].show(&mut measure,app,index);
                            if let Some(rect)=row.expanded_anchor_rect(&measure,key) {
                                anchor_top=start+rect.top()-origin;
                            }
                        }
                    }
                    let delta=visible.top()+y-anchor_top;
                    if delta.abs()>0.5 {
                        ui.scroll_with_delta_animation(egui::vec2(0.,delta),egui::style::ScrollAnimation::none());
                        ui.ctx().request_discard("preserve Intent history anchor");
                    }
                    jumped=target==Some(key);
                }
            }
            // Advance past the full virtual extent, not only its painted rows,
            // before laying out questions or targeting the document end.
            let measured=ui.scope(|ui|list.list.ui_custom_layout(ui,rows.len(),|ui,row_index|{
                let row=&rows[row_index];
                let top=ui.next_widget_position().y;
                row.show(ui,app,index);
                let bottom=ui.next_widget_position().y;
                if next_anchor.is_none() && bottom>visible.top() && top<visible.bottom() {next_anchor=Some(row.anchor(ui,top,visible));}
                1
            })).inner;
            measured_to_end=measured.item_range.end==rows.len();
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
            if preparing || jump_to_end {ui.scroll_to_cursor(Some(egui::Align::BOTTOM));}
            });
            viewport.top()
        });
    if jumped {state.jump=None;}
    conversation::settle_transcript_end(ui.ctx(),&scroll,follow,passive || jump_to_end);
    state.anchor=next_anchor.map(|(key,y)|(key,y-(scroll.state.offset.y-scroll.inner)));
    let over=ui.ctx().pointer_hover_pos().is_some_and(|p|scroll.inner_rect.contains(p));
    if jumped {app.tabs[index].follow=false;}
    else if over && ui.input(|i|i.raw_scroll_delta.y!=0. || i.pointer.any_down()) {
        app.tabs[index].follow=scroll.state.offset.y+scroll.inner_rect.height()>=scroll.content_size.y-4.;
    }
    ui.data_mut(|d|d.insert_temp(selection_id,selection));
    app.put_list(list_key,list);
    let at_bottom=scroll.state.offset.y+scroll.inner_rect.height()>=scroll.content_size.y-1.;
    #[cfg(test)]
    ui.data_mut(|d|d.remove::<egui::Rect>(egui::Id::new("test-intent-jump-end")));
    if !preparing && !at_bottom {
        egui::Area::new(egui::Id::new(("intent-jump-end",id)))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(scroll.inner_rect.center().x,scroll.inner_rect.bottom()-8.))
            .show(ui.ctx(),|ui|{
                let button=design::button(ui,egui::Button::new(crate::tr!("Zum Ende springen")),None);
                #[cfg(test)]
                ui.data_mut(|d|d.insert_temp(egui::Id::new("test-intent-jump-end"),button.rect));
                if button.clicked() {
                    app.tabs[index].scroll_to_end=true;
                    ui.ctx().request_repaint();
                }
            });
    }
    if preparing {
        let at_end=measured_to_end && (scroll.inner-scroll.state.offset.y).abs()<0.5
            && scroll.state.offset.y+scroll.inner_rect.height()>=scroll.content_size.y-1.;
        let layout=egui::util::hash(&(
            &state.layout,state.revision,state.native_revision,
            scroll.inner_rect.width().to_bits(),scroll.inner_rect.height().to_bits(),
            scroll.content_size.y.to_bits(),scroll.state.offset.y.to_bits(),
        ));
        state.presented=at_end && state.prepared_layout==Some(layout);
        state.prepared_layout=at_end.then_some(layout);
        if state.presented && state.jump.is_none() {app.tabs[index].follow=true;}
        ui.ctx().request_discard("complete Intent layout before its first visible frame");
    }
    conversation::show_tool_dialog(ui.ctx(),&native,app.online);
    #[cfg(test)]
    ui.data_mut(|d|{
        d.insert_temp(egui::Id::new("test-intent-history-scroll"),(scroll.id,scroll.inner_rect,scroll.state.offset.y));
        d.insert_temp(egui::Id::new("test-intent-history-visible"),!preparing);
        d.insert_temp(egui::Id::new("test-intent-history-geometry"),(scroll.content_size,scroll.inner,measured_to_end));
    });
    app.tabs[index].intent_history.commands=state.commands.clone();
    app.tabs[index].intent_history=state;
}

#[cfg(test)]
#[path = "../tests/unit/intent_history_view/tests.rs"]
mod tests;
