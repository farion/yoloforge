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
    native_revision: u64,
}

pub(crate) fn enabled(app:&App,index:usize)->bool {
    app.tabs[index].intent.is_some() && app.snapshot.as_deref().is_some_and(|s|
        server_supports(s,factory_protocol::intent_history::CAPABILITY))
}

enum Row {
    Order(Ticket), Settings(Ticket), Section(RunnerCommand,usize), Native(conversation::TranscriptRow),
    Event(TaskHistoryEntry), Input(Input,bool), Pending(RequestId,conversation::SubmittedPrompt),
    Result(CommandId,CommandOutput,u64), Gap(RunnerCommand),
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
            Self::Pending(id,_)=>egui::Id::new(("intent-input",id)),
            Self::Result(id,_,_)=>egui::Id::new(("intent-result",id)),
            Self::Gap(c)=>egui::Id::new(("intent-section",c.id)),
        }
    }
    fn show(&self,ui:&mut egui::Ui,app:&mut App,index:usize) {
        ui.push_id(self.key(),|ui|{
        match self {
            Self::Order(t)=>{
                ui.strong(crate::tr!("Auftrag"));
                conversation::SubmittedPrompt::from_inputs(task_intent_source(t),&t.images,&t.files).show(ui,app,crate::app::BLUE);
            }
            Self::Settings(t)=>crate::intent_details_view::settings(ui,app,index,t),
            Self::Section(c,n)=>{
                let status=match c.state {
                    CommandState::Pending=>crate::tr!("Wartet auf Start"),CommandState::Accepted=>crate::tr!("Arbeitet"),
                    CommandState::Succeeded=>crate::tr!("Abgeschlossen"),CommandState::Failed=>crate::tr!("Fehlgeschlagen"),
                };
                factory_action(ui,&format!("{} · {} · {} · {}",phase_label(c),n,agent_role(c),status),None);
            }
            Self::Native(_)=>unreachable!("native spans use the shared OpenCode display projection"),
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

fn merge_rows(native:Vec<conversation::TranscriptRow>,facts:Vec<Row>)->Vec<Row> {
    let times=native.iter().scan(0,|at,row|{
        if let conversation::TranscriptRow::Message(_,m)=row {*at=conversation::automation_message_time(m);}
        Some(*at)
    }).collect::<Vec<_>>();
    let bounds=|command:CommandId| {
        let mut positions=native.iter().enumerate().filter_map(|(n,row)|
            matches!(row,conversation::TranscriptRow::Message(id,_) if *id==command).then_some(n));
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
            Row::Gap(c)=>(c.created_unix_ms,1,0,Some(c.id)),
            Row::Event(e)=>(e.created_unix_ms,2,e.sequence,e.command_id),
            Row::Input(i,_)=>(i.delivered_unix_ms.unwrap_or(i.accepted_unix_ms),3,i.sequence,i.command_id),
            Row::Result(id,_,at)=>(*at,4,0,Some(*id)),
            Row::Pending(_,_) =>(u64::MAX,5,0,None),
            Row::Native(_)=>unreachable!(),
        };
        let scope=command.and_then(bounds).unwrap_or(0..native.len());
        let slot=match &row {
            Row::Order(_)|Row::Settings(_)=>0,
            Row::Section(c,_)=>bounds(c.id).map(|r|r.start).unwrap_or_else(||factory_protocol::intent_history::causal_slot(&times,scope,at)),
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

pub(crate) fn navigation(app:&mut App,ui:&mut egui::Ui,index:usize,menu:&egui::Response,current:&egui::Response) {
    let Some(id)=app.tabs[index].intent else{return};
    let mut commands=app.tabs[index].intent_history.commands.values().cloned().collect::<Vec<_>>();
    for command in app.tabs[index].phase_commands.values() {
        if !commands.iter().any(|c|c.id==command.id) {commands.push(command.clone());}
    }
    commands.sort_by_key(|c|(c.created_unix_ms,c.id));
    let mut jump=None;
    egui::Popup::menu(menu).show(|ui|{
        for (i,c) in commands.iter().enumerate() {
            let option=ui.selectable_label(false,format!("{} · {} · {}",phase_label(c),i+1,timestamp(c.created_unix_ms)));
            #[cfg(test)]
            ui.data_mut(|d|d.insert_temp(egui::Id::new(("test-intent-section-choice",c.id)),option.rect));
            if option.clicked() {jump=Some(c.id);ui.close();}
        }
        if let Some(before)=app.intent_context_next.get(&id).copied() {
            if ui.button(crate::tr!("Ältere Abschnitte")).clicked() && app.intent_context_pending.insert(id) {
                app.backend.intent_context(id,Some(before));
            }
        }
    });
    #[cfg(test)]
    ui.data_mut(|d|{
        d.insert_temp(egui::Id::new("test-intent-jump-menu"),menu.rect);
        d.insert_temp(egui::Id::new("test-intent-current-step"),current.rect);
    });
    if current.clicked() {
        jump=app.snapshot.as_deref().and_then(|s|app.ticket_for_view(s,id)
            .and_then(|ticket|crate::tab_activity::current_run(s,ticket))).map(|c|c.id)
            .or_else(||commands.last().map(|c|c.id));
    }
    if let Some(jump)=jump {app.tabs[index].intent_history.jump=Some(jump);}
}

fn question_for_composer<'a>(questions:impl Iterator<Item=&'a Question>)->Option<&'a Question> {
    questions.filter(|q|question_blocks_prompt(q)).min_by_key(|q|(!needs_answer(q),q.id))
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
        if state.payload.value.as_ref().is_none_or(|p|p.revision.0<ticket.revision.0) && !state.payload.is_pending() {
            state.payload.fetch(app,&format!("/v1/tasks/{id}"));
        }
    }
    for c in app.tabs[index].phase_commands.values() {state.commands.insert(c.id,c.clone());}
    let mut commands=state.commands.values().cloned().collect::<Vec<_>>();
    if !commands.is_empty() {app.tabs[index].awaiting_session=false;}
    commands.sort_by_key(|c|(c.created_unix_ms,c.id));
    if let Some(target)=state.jump {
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
    let question=question_for_composer(questions.iter().filter(|q|
        question_metadata_only(q) || crate::dialogs::session_question_fields(q).is_some()));
    for q in questions.iter().filter(|q|question_metadata_only(q)) {
        app.load_question_details_for_tab(index,q,false);
    }
    let blocked=design::offline(app.online).or((mode==ComposerMode::Locked).then_some(crate::tr!("Senden ist während Review und Integration gesperrt.")))
        .or((mode==ComposerMode::Answer && question.is_none()).then_some(crate::tr!("Antwort benötigt")));
    let panel=egui::TopBottomPanel::bottom(egui::Id::new(("intent-composer",id))).show_inside(ui,|ui|{
        let current=crate::tab_activity::current_run(&snapshot,&ticket).or_else(||
            ticket.execution_command.and_then(|id|snapshot.commands.iter().find(|c|c.id==id)
                .or_else(||state.commands.get(&id))));
        let mut footer=crate::dialogs::SessionPromptFooter::default();
        footer.details=app.session_execution_details(current,None,ticket.project_id);
        footer.status=Some(current.map(|c|(session_status(&snapshot,c).into(),crate::views::pill_status_color(session_status(&snapshot,c))))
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
    if let Some(payload)=&state.payload.value {rows.push(Row::Order(payload.clone()));}
    rows.push(Row::Settings(ticket.clone()));
    // Archive identity/position is authoritative within a native execution.
    // Only the execution envelopes and Factory events are ordered by time.
    for c in commands.iter().filter(|c|tab.initialized.contains(&c.id)||c.state==CommandState::Pending||c.kind!=CommandKind::RunAgent) {
        rows.push(Row::Section(c.clone(),0));
        if c.kind!=CommandKind::RunAgent {
            if let Some(result)=tab.execution_details.get(&c.id).and_then(|c|c.result.clone()).or_else(||c.result.clone()) {
                let at=factory_protocol::intent_history::completion_time(state.events.values(),c.id,c.state)
                    .or_else(||commands.iter().skip_while(|next|next.id!=c.id).nth(1).map(|next|next.created_unix_ms))
                    .unwrap_or(u64::MAX);
                rows.push(Row::Result(c.id,result,at));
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
            if !state.inputs.values().any(|i|i.request_id==request_id)
                && !native_positions.contains_key(&factory_protocol::queued_prompt_message_id(request_id)) {
                if let Some(prompt)=conversation::SubmittedPrompt::from_request(&request.body) {rows.push(Row::Pending(request_id,prompt));}
            }
        }
    }
    let sources=state.commands.keys().copied().collect();
    let mut native=conversation::transcript_rows_for_sources(entries,Some(&snapshot),app.tabs[index].root,None,
        &app.tabs[index].question_details,Some(&sources));
    // Open questions use the shared controls below the history, not a second
    // inline editor at their archived position. Keep the native tool call.
    native.retain(|row|!matches!(row,conversation::TranscriptRow::Question(q)
        if questions.iter().any(|open|open.id==q.id)));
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
    let follow=app.tabs[index].follow && state.jump.is_none();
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
    let list_key=format!("intent-history/{id}");
    let mut list=app.take_list(&list_key,egui::util::hash(&(&state.layout,state.revision,state.native_revision)));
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
            crate::intent_details_view::problems(ui,app,&snapshot,&ticket);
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
            list.list.ui_custom_layout(ui,rows.len(),|ui,row_index|{
                let row=&rows[row_index];
                let top=ui.next_widget_position().y;
                row.show(ui,app,index);
                let bottom=ui.next_widget_position().y;
                if next_anchor.is_none() && bottom>visible.top() && top<visible.bottom() {next_anchor=Some(row.anchor(ui,top,visible));}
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
    conversation::show_tool_dialog(ui.ctx(),&native,app.online);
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

    fn native(command:CommandId,id:&str,time:u64)->conversation::TranscriptRow {
        let mut m=message(id,time,id);
        Arc::make_mut(&mut m).message["time"]["created"]=json!(time);
        conversation::TranscriptRow::Message(command,m)
    }
    fn event(sequence:u64,time:u64,command:CommandId)->Row {
        Row::Event(TaskHistoryEntry {sequence,created_unix_ms:time,message:sequence.to_string(),
            level:factory_protocol::TaskHistoryLevel::Info,log:None,command_id:Some(command),factory_order:None})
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
        let current=rect("test-intent-current-step");
        assert!(jump.left()>=pill.right());
        assert!(current.left()>=jump.right());
        assert!((jump.center().y-pill.center().y).abs()<4.);
    }

    #[test]
    fn footer_uses_the_current_execution_model_runner_and_native_completion() {
        let (mut app,_,root)=setup();
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut next=s.commands[0].clone();
        next.id=CommandId::new();
        let profile=&mut next.agent_spec.as_mut().unwrap().profile;
        profile.model_id="Current-model".into();
        profile.provider_id="Current-provider".into();
        s.commands.push(next.clone());
        s.tickets[0].execution_command=Some(next.id);
        app.tabs[0].phase_commands.insert(next.id,next.clone());
        app.tabs[0].initialized.insert(next.id);
        app.tabs[0].archives.insert(next.id,vec![]);
        for _ in 0..3 {draw(&mut app,vec![]);}
        let text=draw(&mut app,vec![]);
        assert!(text.iter().any(|t|t.contains("Current-model / Current-provider · Test-Runner")),"{text:?}");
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
        assert!(text.iter().any(|t|t.starts_with(crate::tr!("Abgeschlossen")) && t.contains("Current-model / Current-provider")));
        assert!(!app.backend.context().data(|d|d.get_temp::<bool>(egui::Id::new("test-intent-footer-active"))).unwrap());
        app.tabs[0].selected_execution=Some(root);
        let intent=app.tabs[0].intent.unwrap();
        app.write("input","POST",format!("/v1/tasks/{intent}/inputs"),
            json!({"request_id":RequestId::new(),"prompt":"Followup","images":[],"files":[],"delivery":"steer"}));
        draw(&mut app,vec![]);
        assert!(app.backend.context().data(|d|d.get_temp::<bool>(egui::Id::new("test-intent-footer-active"))).unwrap(),
            "submission starts the dots immediately, independently of a historical section selection");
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
                        let ([more,current,jump],accept)=design::intent_history_content_header(ui,"Long Intent title that must elide",[
                            (egui_phosphor::regular::DOTS_THREE,crate::tr!("Statistik"),None),
                            (egui_phosphor::regular::ARROW_DOWN,crate::tr!("Aktueller Schritt"),None),
                            (egui_phosphor::regular::LIST,crate::tr!("Zu Abschnitt springen"),None)],
                            Some((crate::tr!("Warten auf Abnahme"),crate::app::PURPLE)),
                            Some((egui_phosphor::regular::CHECK,crate::tr!("Abgeschlossen"),None)));
                        let pill=ui.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-title-pill"))).unwrap();
                        let accept=accept.unwrap();
                        assert!(pill.right()<=jump.rect.left());
                        assert!(jump.rect.right()<=current.rect.left());
                        assert!(current.rect.right()<=accept.rect.left());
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
        let text=draw(&mut app,vec![]);
        assert_eq!(text.iter().filter(|text|text.as_str()=="Confirm saved form").count(),1,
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
        let key=format!("submitted/{:016x}",egui::util::hash((&image.mime,&image.data)));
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
            log:Some("Original detail".into()),command_id:None,factory_order:None};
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

    #[test]
    fn queued_answers_do_not_hide_the_next_open_question() {
        let app=crate::tests::fixture();
        let mut queued=app.snapshot.as_ref().unwrap().questions[0].clone();
        queued.id="00000000-0000-0000-0000-000000000001".parse().unwrap();
        queued.state=QuestionState::AnswerQueued;
        let mut pending=queued.clone();
        pending.id="00000000-0000-0000-0000-000000000002".parse().unwrap();
        pending.state=QuestionState::Pending;
        assert_eq!(question_for_composer([&queued,&pending].into_iter()).unwrap().id,pending.id);
        assert_eq!(question_for_composer([&pending,&queued].into_iter()).unwrap().id,pending.id);
    }

    #[test]
    fn historical_execution_details_belong_to_the_intent_not_only_its_current_session() {
        let (mut app,_,root)=setup();
        let mut historical=app.tabs[0].intent_history.commands[&root].clone();
        historical.id=CommandId::new();
        historical.agent_spec=None;
        historical.agent_progress=None;
        historical.kind=CommandKind::TargetGit;
        historical.state=CommandState::Succeeded;
        historical.result=Some(CommandOutput::TargetGit {git_summary:"Complete historical Git output".into(),git_succeeded:true});
        let mut header=historical.clone();
        header.result=None;
        app.tabs[0].intent_history.commands.insert(header.id,header.clone());
        app.backend.emit_for_test(crate::backend::Event::SessionExecution(app.tabs[0].root,historical.id,Ok(historical.clone())));
        app.receive();
        assert!(app.tabs[0].execution_details.contains_key(&historical.id));
        app.backend.emit_for_test(crate::backend::Event::IntentPhaseRefresh(app.tabs[0].intent.unwrap(),
            Ok(Box::new(factory_protocol::desktop_reads::IntentContext {
                intent:factory_protocol::desktop_reads::IntentRow::from_ticket(&app.snapshot.as_ref().unwrap().tickets[0]),
                commands:vec![header],streams:vec![],questions:vec![],next_before:None,problem:None,
                runner_offline:false,integration:None,review_outcomes:Default::default(),
            }))));
        app.receive();
        assert!(app.tabs[0].intent_history.commands[&historical.id].result.is_some(),
            "A compact phase refresh must not erase the full output");
        let unrelated=CommandId::new();
        historical.id=unrelated;
        app.backend.emit_for_test(crate::backend::Event::SessionExecution(app.tabs[0].root,unrelated,Ok(historical)));
        app.receive();
        assert!(!app.tabs[0].execution_details.contains_key(&unrelated),
            "An unrelated execution must not enter this Intent");
    }

    #[test]
    fn archive_retry_resumes_from_the_existing_cursor_without_erasing_history() {
        let (mut app,_,command)=setup();
        let entry=message("keep-this-message",1,"Retained native history");
        app.tabs[0].archives.get_mut(&command).unwrap().push(entry);
        app.tabs[0].cursors.insert(command,42);
        app.tabs[0].archive_errors.insert(command,"Native archive fixture unavailable".into());
        app.tabs[0].follow=false;
        for _ in 0..4 {draw(&mut app,vec![]);}
        let rect=app.backend.context().data(|d|d.get_temp::<egui::Rect>(
            egui::Id::new(("test-intent-archive-retry",command)))).unwrap();
        draw(&mut app,crate::tests::click_events(rect.center()));
        assert_eq!(app.tabs[0].loading[&command].1,ArchiveRead::Newer(42));
        assert_eq!(app.tabs[0].archives[&command][0].message["id"],"keep-this-message");
    }

    #[test]
    fn failed_question_detail_read_is_retryable_without_requesting_on_every_frame() {
        let mut question=crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
        let (mut app,_,command)=setup();
        question.command_id=command;
        question.state=QuestionState::Pending;
        question.external.payload=json!({"_factory_metadata_only":true});
        let id=question.id;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.push(question);
        app.tabs[0].question_details_failed=true;
        for _ in 0..4 {draw(&mut app,vec![]);}
        assert!(app.tabs[0].question_details_loading.is_empty());
        let rect=app.backend.context().data(|d|d.get_temp::<egui::Rect>(
            egui::Id::new(("test-intent-question-retry",id)))).unwrap();
        draw(&mut app,crate::tests::click_events(rect.center()));
        assert!(!app.tabs[0].question_details_failed);
        assert!(app.tabs[0].question_details_loading.contains(&id));
    }
}
