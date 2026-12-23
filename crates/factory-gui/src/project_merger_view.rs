//! A logical project tab, independent of the worker's current native session.
use crate::{app::App,backend::Failure,design};
use factory_core::{ProjectId,CommandId,RequestId};
use factory_protocol::project_sync::MergerView;
use std::time::{Instant,Duration};

fn supported(app: &App) -> bool {
    app.snapshot.as_ref().is_some_and(|s|crate::model::server_supports(s,
        factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY))
}

pub(crate) fn open(app: &mut App, project: ProjectId) {
    if let Some(index)=app.tabs.iter().position(|t|t.merger && t.project==project) {
        app.active_tab=index+1;
    } else {
        let key=app.snapshot.as_ref().and_then(|s|s.projects.iter().find(|p|p.id==project))
            .map(|p|if p.key.is_empty() {p.name.clone()} else {p.key.clone()}).unwrap_or_default();
        app.push_session_tab(project,CommandId::new(),format!("{key} Integrator"),None);
        let tab=app.tabs.last_mut().expect("new Merger tab");
        tab.merger=true;tab.awaiting_session=true;
        tab.merger_draft=app.settings.merger_drafts.iter().find(|d|d.server==app.server && d.project==project)
            .map(|d|d.prompt.clone()).unwrap_or_default();
    }
    if supported(app) {
        refresh(app,project);
    }
}

fn refresh(app:&mut App,project:ProjectId) {
    let Some(tab)=app.tabs.iter_mut().find(|tab|tab.merger && tab.project==project) else {return;};
    if tab.merger_reading {return;}
    tab.merger_reading=true;
    tab.merger_poll=Instant::now();
    let before=tab.merger_git_before;
    let tasks_before=tab.merger_tasks_before;
    app.backend.project_merger_tasks(project,requests(app,project),before,tasks_before);
}

pub(crate) fn refresh_after_cleanup(app: &mut App) {
    let projects: Vec<_> = app.tabs.iter().filter(|tab|tab.merger).map(|tab|tab.project).collect();
    for project in projects {
        if let Some(tab) = app.tabs.iter_mut().find(|tab|tab.merger && tab.project==project) {
            tab.merger_git_before = None;
            tab.merger_tasks_before=None;
        }
        refresh(app, project);
    }
}

pub(crate) fn open_validation(app:&mut App,project:ProjectId,integration:u64) {
    app.backend.context().data_mut(|d|d.insert_temp(egui::Id::new("validation-log-project"),(project,integration)));
    if let Some(tab)=app.tabs.iter_mut().find(|t|t.merger && t.project==project) {
        tab.merger_git_before=None;
        tab.merger_git_next=None;
    }
    open(app,project);
}

pub(crate) fn receive(app: &mut App, project: ProjectId, result: Result<MergerView,Failure>) {
    let Some(index)=app.tabs.iter().position(|t|t.merger && t.project==project) else {return;};
    match result {
        Ok(view)=>{
            if let Some(integration)=view.git_integration {
                if view.cleared_through_ms != app.tabs[index].merger_cleared_through_ms { return; }
                let ctx=app.backend.context();
                ctx.data_mut(|d|{
                    d.insert_temp(egui::Id::new(("task-git-loading",project,integration)),false);
                    d.insert_temp(egui::Id::new(("task-git-loaded",project,integration)),true);
                    d.insert_temp(egui::Id::new(("task-git-next",project,integration)),view.git_next_before);
                });
                for git in view.git_operations {
                    if !app.tabs[index].merger_git.iter().any(|g|g.sequence==git.sequence) {app.tabs[index].merger_git.push(std::sync::Arc::new(git));}
                }
                for event in view.integration_events {
                    if !app.tabs[index].merger_events.iter().any(|e|e.sequence==event.sequence) {app.tabs[index].merger_events.push(std::sync::Arc::new(event));}
                }
                return;
            }
            if view.cleared_through_ms > app.tabs[index].merger_cleared_through_ms {
                app.backend.context().data_mut(|d| {
                    d.remove::<Vec<String>>(egui::Id::new(("integrator-task-order",project)));
                });
                let old = &mut app.tabs[index];
                let mut tab = App::new_session_tab(project, CommandId::new(), old.title.clone(), None);
                tab.merger = true;
                tab.awaiting_session = true;
                tab.merger_draft = std::mem::take(&mut old.merger_draft);
                tab.merger_cleared_through_ms = view.cleared_through_ms;
                tab.merger_git_before = view.git_before;
                app.tabs[index] = tab;
            } else if view.cleared_through_ms < app.tabs[index].merger_cleared_through_ms {
                // A response sent before cleanup must not resurrect old pages.
                app.tabs[index].merger_reading = false;
                return;
            }
            app.tabs[index].merger_reading=false;
            app.tabs[index].merger_poll=Instant::now();
            app.tabs[index].merger_read_error=None;
            let focus=app.backend.context().data(|d|d.get_temp::<(ProjectId,u64)>(egui::Id::new("validation-log-project")));
            if let Some((_,integration))=focus.filter(|(owner,_)|*owner==project && view.git_before.is_none()) {
                if let Some(run)=view.validations.iter().filter(|run|run.integration==integration).max_by_key(|run|run.started_ms) {
                    app.backend.context().data_mut(|d|{
                        d.remove::<(ProjectId,u64)>(egui::Id::new("validation-log-project"));
                        d.insert_temp(script_dialog_id(),run.clone());
                    });
                }
            }
            let before=app.settings.merger_submissions.len();
            app.settings.merger_submissions.retain(|submission| {
                if submission.server!=app.server || submission.project!=project {return true;}
                match view.prompts.iter().find(|p|p.request==submission.request) {
                    Some(p)=>!(p.finished && p.root.is_some() && view.root.is_some() && p.root!=view.root),
                    None=>app.settings.pending.iter().any(|r|r.id==submission.local_request && r.server==app.server),
                }
            });
            app.settings_dirty|=before!=app.settings.merger_submissions.len();
            for assignment in &view.prompts {
                if let Some(submission)=app.settings.merger_submissions.iter_mut()
                    .find(|s|s.server==app.server && s.project==project && s.request==assignment.request) {
                    if submission.command!=assignment.command {
                        submission.command=assignment.command;
                        app.settings_dirty=true;
                    }
                }
            }
            app.tabs[index].merger_blocker=view.blocker;
            app.tabs[index].merger_preparing=view.preparing;
            if let Some(root)=view.root {
                if app.tabs[index].root!=root {
                    let old=&mut app.tabs[index];
                    let mut tab=App::new_session_tab(project,root,old.title.clone(),None);
                    tab.merger=true;
                    tab.merger_draft=std::mem::take(&mut old.merger_draft);
                    tab.merger_prompt_request=old.merger_prompt_request;
                    tab.merger_sent_prompt=old.merger_sent_prompt.take();
                    tab.merger_git_before=old.merger_git_before;
                    tab.merger_tasks_before=old.merger_tasks_before;
                    tab.merger_tasks_next=old.merger_tasks_next;
                    tab.merger_cleared_through_ms=old.merger_cleared_through_ms;
                    tab.merger_preparing=old.merger_preparing;
                    tab.merger_blocker=old.merger_blocker.take();
                    tab.merger_git=std::mem::take(&mut old.merger_git);
                    tab.merger_events=std::mem::take(&mut old.merger_events);
                    tab.merger_handoffs=std::mem::take(&mut old.merger_handoffs);
                    tab.merger_validations=std::mem::take(&mut old.merger_validations);
                    tab.merger_git_next=old.merger_git_next;
                    tab.merger_integration=old.merger_integration.take();
                    tab.merger_tasks=std::mem::take(&mut old.merger_tasks);
                    app.tabs[index]=tab;
                }
                app.tabs[index].awaiting_session=false;
                app.backend.session_context(root,None);
            }
            if app.tabs[index].merger_git_before==view.git_before && app.tabs[index].merger_tasks_before==view.tasks_before {
                app.tabs[index].merger_tasks_next=view.tasks_next_before;
                for git in view.git_operations {
                    if !app.tabs[index].merger_git.iter().any(|g|g.sequence==git.sequence) {app.tabs[index].merger_git.push(std::sync::Arc::new(git));}
                }
                for event in view.integration_events {
                    if !app.tabs[index].merger_events.iter().any(|e|e.sequence==event.sequence) {app.tabs[index].merger_events.push(std::sync::Arc::new(event));}
                }
                for handoff in view.handoffs {
                    if !app.tabs[index].merger_handoffs.iter().any(|h|h.sequence==handoff.sequence) {app.tabs[index].merger_handoffs.push(handoff);}
                }
                for run in view.validations {
                    if let Some(old)=app.tabs[index].merger_validations.iter_mut().find(|r|r.id==run.id) {*old=std::sync::Arc::new(run);}
                    else {app.tabs[index].merger_validations.push(std::sync::Arc::new(run));}
                }
                app.tabs[index].merger_integration=view.integration_progress;
                for task in view.tasks {
                    let old=app.tabs[index].merger_tasks.iter_mut().find(|t|t.integration==task.integration);
                    let changed=old.as_ref().is_none_or(|old|old.progress.status!=task.progress.status
                        || old.progress.commit!=task.progress.commit || old.progress.working!=task.progress.working);
                    if changed {
                        app.backend.context().data_mut(|d|{
                            d.insert_temp(egui::Id::new(("task-git-loaded",project,task.integration)),false);
                            d.insert_temp(egui::Id::new(("task-git-error",project,task.integration)),None::<String>);
                        });
                    }
                    if let Some(old)=old {*old=task;}
                    else {app.tabs[index].merger_tasks.push(task);}
                }
                app.tabs[index].merger_git_next=view.git_next_before;
            }
        },
        Err(error)=>{
            app.tabs[index].merger_reading=false;
            app.tabs[index].merger_poll=Instant::now();
            if app.tabs[index].merger_read_error.as_deref()!=Some(&error.message) {
                app.action_errors.push((crate::overview::now_ms(),error.message.clone()));
                if app.action_errors.len()>50 {app.action_errors.remove(0);}
                app.notice_error(crate::tr!("Projekt-Merger konnte nicht geladen werden: {}",error.message));
            }
            app.tabs[index].merger_read_error=Some(error.message);
        },
    }
}

fn task_cache_id(name:&str,project:ProjectId,integration:u64,intent:Option<factory_core::TicketId>)->egui::Id {
    intent.map_or_else(||egui::Id::new((name,project,integration)),|intent|egui::Id::new((name,project,integration,intent)))
}

pub(crate) fn receive_task(app:&mut App, project:ProjectId, integration:u64, intent:Option<factory_core::TicketId>, result:Result<MergerView,Failure>) {
    let ctx=app.backend.context();
    ctx.data_mut(|d| {
        d.insert_temp(task_cache_id("task-git-loading",project,integration,intent),false);
        d.insert_temp(task_cache_id("task-git-error",project,integration,intent),result.as_ref().err().map(|e|e.message.clone()));
    });
    if let (Some(intent),Ok(view))=(intent,&result) {
        ctx.data_mut(|d|{
            d.insert_temp(task_cache_id("task-git-loaded",project,integration,Some(intent)),true);
            d.insert_temp(task_cache_id("task-git-next",project,integration,Some(intent)),view.git_next_before);
        });
        for tab in app.tabs.iter_mut().filter(|tab|tab.project==project && tab.intent==Some(intent)
            && tab.merger_tasks.iter().any(|task|task.integration==integration)) {
            merge_journal(tab,view);
        }
    }
    if intent.is_none() && result.is_ok() {receive(app,project,result);}
}

fn merge_journal(tab:&mut crate::app::SessionTab,view:&MergerView) {
    for git in &view.git_operations {
        if !tab.merger_git.iter().any(|g|g.sequence==git.sequence) {tab.merger_git.push(std::sync::Arc::new(git.clone()));}
    }
    for event in &view.integration_events {
        if !tab.merger_events.iter().any(|e|e.sequence==event.sequence) {tab.merger_events.push(std::sync::Arc::new(event.clone()));}
    }
}

/// Reuse the project Integrator's model and renderer, never the Intent event log.
pub(crate) fn prepare_intent(app:&mut App,index:usize) {
    let Some(view)=app.tabs[index].intent.and_then(|id|app.intent_integrations.get(&id))
        .and_then(|integration|integration.timeline.as_ref()).cloned() else {return;};
    let tab=&mut app.tabs[index];
    if tab.merger_tasks.iter().map(|task|task.integration).collect::<Vec<_>>()
        !=view.tasks.iter().map(|task|task.integration).collect::<Vec<_>>() {
        tab.merger_git.clear();
        tab.merger_events.clear();
    }
    for task in &view.tasks {
        if tab.merger_tasks.iter().find(|old|old.integration==task.integration)
            .is_some_and(|old|old.progress.status!=task.progress.status
                || old.progress.commit!=task.progress.commit || old.progress.working!=task.progress.working) {
            app.backend.context().data_mut(|d|{
                d.insert_temp(task_cache_id("task-git-loaded",tab.project,task.integration,tab.intent),false);
                d.insert_temp(task_cache_id("task-git-error",tab.project,task.integration,tab.intent),None::<String>);
            });
        }
    }
    tab.merger_tasks=view.tasks.clone();
    tab.merger_preparing=view.preparing;
    tab.merger_blocker=view.blocker.clone();
    tab.merger_validations=view.validations.iter().cloned().map(std::sync::Arc::new).collect();
    tab.merger_handoffs=view.handoffs.clone();
    for task in &view.tasks {
        app.backend.context().data_mut(|d| {
            if !d.get_temp::<bool>(task_cache_id("task-git-loaded",tab.project,task.integration,tab.intent)).unwrap_or(false) {
                d.insert_temp(task_cache_id("task-git-next",tab.project,task.integration,tab.intent),view.git_next_before);
            }
        });
    }
    merge_journal(tab,&view);
}

pub(crate) fn tick(app: &mut App) {
    if !app.online {return;}
    let Some(index)=app.active_tab.checked_sub(1).filter(|i|*i<app.tabs.len()) else {return;};
    if !app.tabs[index].merger {return;}
    if !supported(app) {
        app.tabs[index].merger_blocker=Some("server_upgrade".into());
        return;
    }
    if let Some(id)=app.tabs[index].merger_prompt_request {
        if let Some(result)=app.responses.get(&id) {
            if result.is_ok() {
                if app.tabs[index].merger_sent_prompt.as_deref()==Some(app.tabs[index].merger_draft.as_str()) {
                    app.tabs[index].merger_draft.clear();
                    let project=app.tabs[index].project;
                    app.settings.merger_drafts.retain(|d|d.server!=app.server || d.project!=project);
                    app.settings_dirty=true;
                }
                app.notice(crate::tr!("Prompt für den Projekt-Merger eingereiht."));
            } else if matches!(result,Err(error) if !error.uncertain) {
                app.settings.merger_submissions.retain(|s|s.local_request!=id || s.server!=app.server);
                app.settings_dirty=true;
            }
            app.tabs[index].merger_prompt_request=None;
            app.tabs[index].merger_sent_prompt=None;
        }
    }
    let interval=if app.tabs[index].merger_read_error.is_some() {10} else {3};
    if !app.tabs[index].merger_reading && app.tabs[index].merger_poll.elapsed()>=Duration::from_secs(interval) {
        let project=app.tabs[index].project;
        refresh(app,project);
    }
}

fn requests(app: &App, project: ProjectId) -> Vec<RequestId> {
    app.settings.merger_submissions.iter().filter(|s|s.server==app.server && s.project==project)
        .take(16).map(|s|s.request).collect()
}

pub(crate) fn pending_entries(app: &mut App, index: usize) -> std::collections::BTreeMap<u64,(crate::conversation::SubmittedPrompt,egui::Color32)> {
    let tab=&app.tabs[index];
    let project=tab.project;
    let archived=tab.archives.values().flatten().filter_map(|m|m.message["id"].as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let before=app.settings.merger_submissions.len();
    app.settings.merger_submissions.retain(|s|s.server!=app.server || s.project!=project
        || !s.command.is_some_and(|c|archived.contains(factory_core::agent_message_id(c).as_str())));
    app.settings_dirty|=before!=app.settings.merger_submissions.len();
    app.settings.merger_submissions.iter().filter(|s|s.server==app.server && s.project==project).map(|s| {
        let rejected=app.responses.get(&s.local_request).is_some_and(|r|matches!(r,Err(e) if !e.uncertain));
        (s.local_request,(crate::conversation::SubmittedPrompt::new(&s.prompt,std::iter::empty::<&str>()),
            if rejected {crate::app::RED} else {crate::conversation::PENDING_PROMPT_MARKER}))
    }).collect()
}

pub(crate) fn blocker(ui: &mut egui::Ui, app: &mut App, index: usize) {
    let Some(code)=app.tabs[index].merger_blocker.clone() else {return;};
    ui.label(blocker_label(&code));
    if matches!(code.as_str(), "workspace_failed" | "prompt_unconfirmed") {
        let label=if code=="workspace_failed" {crate::tr!("Merger-Vorbereitung erneut starten")}
            else {crate::tr!("Prüfen und bei fehlender Zustellung erneut senden")};
        if design::button(ui,egui::Button::new(label),design::offline(app.online)).clicked() {
            let project=app.tabs[index].project;
            app.write(label,"POST",format!("/v1/projects/{project}/merger/retry"),serde_json::json!(RequestId::new()));
        }
    }
}

fn blocker_label(code: &str) -> &'static str {
    match code {
        "server_upgrade"=>crate::tr!("Factory und GUI für den Factory-internen Merger gemeinsam aktualisieren."),
        "legacy_takeover_required"=>crate::tr!("Der bestehende Merger muss vor der Factory-Übernahme geprüft werden. Arbeitsstand und Verlauf bleiben erhalten."),
        "prompt_unconfirmed"=>crate::tr!("Der Prompt fehlt bisher in Verlauf und Inbox. Erneut prüfen und nur bei inaktiver Session nochmals senden; laufende Turns bleiben unangetastet."),
        "execution_idle"=>crate::tr!("OpenCode ist inaktiv. Die Factory wartet auf das Turn-Ergebnis."),
        "opencode_unavailable"=>crate::tr!("Die Factory kann OpenCode nicht erreichen. Factory-Log und Modellzugang prüfen; automatischer Wiederholungsversuch folgt."),
        "archive_failed"=>crate::tr!("Der Merger-Verlauf konnte nicht gespeichert werden. Factory-Speicher und Log prüfen."),
        "git_failed"=>crate::tr!("Git-Integration fehlgeschlagen. Factory-Log und Git-Speicher prüfen; automatischer Wiederholungsversuch folgt."),
        "validation_failed"=>crate::tr!("Validierung fehlgeschlagen"),
        "worker_missing"=>crate::tr!("Der bestehende Merger muss vor der Factory-Übernahme geprüft werden. Arbeitsstand und Verlauf bleiben erhalten."),
        "model_missing"=>crate::tr!("Merger-Modell oder Zugang nicht bereit. In Settings → Default-Modelle und Provider prüfen."),
        "factory_state"=>crate::tr!("Zuerst den Factory-Stand in Synchronisation klären."),
        "paused"=>crate::tr!("Projekt pausiert. Im Projektmenü die Verarbeitung fortsetzen."),
        "agent_failed"=>crate::tr!("Die Factory setzt die Konfliktlösung nach einer kurzen Wartezeit automatisch fort. Arbeitsstand und Verlauf bleiben erhalten."),
        "busy"=>crate::tr!("Der Projekt-Merger wartet auf seinen Arbeitsbereich oder einen freien Merge-Slot."),
        _=>crate::tr!("Merger-Arbeitsbereich nicht bereit. Factory-Log prüfen und Vorbereitung erneut starten."),
    }
}

fn shell_argument(argument: &str) -> String {
    if !argument.is_empty() && argument.bytes().all(|c|c.is_ascii_alphanumeric() || b"/._-=:".contains(&c)) {
        argument.into()
    } else {format!("'{}'",argument.replace('\'',"'\\''"))}
}

pub(crate) fn timeline_steps(tab: &crate::app::SessionTab) -> Vec<TimelineStep> {
    tab.merger_git.iter().cloned().map(TimelineStep::Git)
        .chain(validation_steps(tab.merger_validations.iter().cloned()))
        .chain(tab.merger_events.iter().cloned().map(TimelineStep::Integration))
        .chain(tab.merger_handoffs.iter().cloned().map(TimelineStep::Handoff)).collect()
}

fn row_owner(row:&crate::conversation::TranscriptRow, tasks:&[factory_protocol::project_sync::MergerTask]) -> String {
    use crate::conversation::TranscriptRow::*;
    let integration=match row {
        Factory(TimelineStep::Git(g))=>g.integration,
        Factory(TimelineStep::Integration(e))=>Some(e.integration),
        Factory(TimelineStep::Validation(v)|TimelineStep::ValidationHandoff(v))=>Some(v.integration),
        Factory(TimelineStep::Handoff(h))=>h.integration,
        Factory(TimelineStep::Progress(p))=>Some(p.integration),
        Message(command,_)=>tasks.iter().find(|t|t.commands.contains(command)).map(|t|t.integration),
        Question(q)=>tasks.iter().find(|t|t.commands.contains(&q.command_id)).map(|t|t.integration),
        _=>None,
    };
    if let Some(id)=integration {return format!("integration/{id}");}
    if let Factory(TimelineStep::Git(git))=row {
        if let Some(batch)=git.batch {return format!("git-batch/{batch}");}
    }
    match row {
        Message(command,_)=>format!("command/{command}"),
        Question(q)=>format!("command/{}",q.command_id),
        Factory(TimelineStep::Git(_))=>"sync/legacy".into(),
        Factory(step)=>format!("step/{:?}",step.key()),
    }
}

fn retain_task_order(order:&mut Vec<String>, incoming:impl Iterator<Item=String>) {
    for key in incoming {if !order.contains(&key) {order.push(key);}}
}

fn task_title(task:&factory_protocol::project_sync::MergerTask)->String {
    if matches!(task.progress.validation_state.as_deref(),Some("queued"|"running")) {
        return validation_task_title(task.intent_key.as_deref(),task.integration);
    }
    if task.source.starts_with("release/") {
        return format!("{} · #{}",crate::tr!("Release-Ergebnis integrieren"),task.integration);
    }
    if task.title.is_some() || task.intent_key.is_some() {
        return crate::tr!("{} „{}“ integrieren",task.intent_key.as_deref().unwrap_or("Intent"),task.title.as_deref().unwrap_or(""));
    }
    let name=task.source_name.as_deref().unwrap_or_else(||task.source.split_once('/').map(|(_,id)|id).unwrap_or(&task.source));
    if task.source.starts_with("desktop/") || task.source.starts_with("personal/") || task.source.starts_with("merger/") {
        let action=if task.progress.status==IntegrationStatus::Conflict {crate::tr!("Sync reparieren")} else {crate::tr!("Sync durchführen")};
        format!("{action} · {name} · #{}",task.integration)
    } else {crate::tr!("Intents integrieren").into()}
}

fn validation_task_title(intent_key:Option<&str>,integration:u64)->String {
    match intent_key {
        Some(key)=>crate::tr!("{} für die Integration validieren",key),
        None=>crate::tr!("Integration #{} validieren",integration),
    }
}

fn fallback_task_title(key:&str,rows:&[crate::conversation::TranscriptRow])->String {
    use crate::conversation::TranscriptRow;
    if let Some(run)=rows.iter().find_map(|row|match row {
        TranscriptRow::Factory(TimelineStep::Validation(run)|TimelineStep::ValidationHandoff(run))=>Some(run),
        _=>None,
    }) {
        return validation_task_title(None,run.integration);
    }
    if key=="workspace" || matches!(rows.first(),Some(TranscriptRow::Factory(TimelineStep::Git(_)))) {
        return crate::tr!("Sync durchführen").into();
    }
    if let Some(integration)=key.strip_prefix("integration/") {
        return crate::tr!("Integration #{} verarbeiten",integration);
    }
    crate::tr!("Integrator-Auftrag").into()
}

fn repairing_validation(progress:&MergerIntegrationProgress, rows:&[crate::conversation::TranscriptRow])->bool {
    progress.status==IntegrationStatus::Conflict && rows.iter().filter_map(|row|match row {
        crate::conversation::TranscriptRow::Factory(TimelineStep::Validation(run))=>Some(run),
        _=>None,
    }).max_by_key(|run|run.queued_ms.unwrap_or(run.started_ms))
        .is_some_and(|run|matches!(run.state.as_str(),"failed"|"script_error"))
}

fn progress_task_status(progress:&MergerIntegrationProgress)->crate::conversation::TaskStatus {
    use crate::conversation::TaskStatus;
    if progress.status==IntegrationStatus::Integrated {TaskStatus::Succeeded}
    else if progress.blocker.is_some() {TaskStatus::Failed}
    else if progress.working {TaskStatus::Running}
    else {TaskStatus::Waiting}
}

/// One expandable parent per durable job. Status updates never become new parents.
pub(crate) fn show_tasks(ui:&mut egui::Ui, app:&mut App, index:usize, rows:&[crate::conversation::TranscriptRow]) -> bool {
    use crate::conversation::{self,TranscriptRow};
    if app.tabs[index].intent.is_some() {
        return show_intent_timeline(ui,app,index,rows);
    }
    let tab=&app.tabs[index];
    let tasks=tab.merger_tasks.clone();
    let project=tab.project;
    let intent=tab.intent;
    let mut groups=std::collections::BTreeMap::<String,Vec<TranscriptRow>>::new();
    let mut incoming=Vec::new();
    for task in &tasks {
        let key=format!("integration/{}",task.integration);
        incoming.push(key.clone());
        groups.entry(key).or_default();
    }
    for row in rows {
        let key=row_owner(row,&tasks);
        incoming.push(key.clone());
        groups.entry(key).or_default().push(row.clone());
    }
    let preparing=tab.merger_preparing || tab.merger_blocker.is_some();
    if preparing {incoming.push("workspace".into());groups.entry("workspace".into()).or_default();}
    let order_id=intent.map_or_else(||egui::Id::new(("integrator-task-order",project)),
        |intent|egui::Id::new(("integrator-task-order",project,intent)));
    let mut order=ui.data(|d|d.get_temp::<Vec<String>>(order_id)).unwrap_or_default();
    for task in &tasks {
        for command in &task.commands {
            for key in &mut order {
                if *key==format!("command/{command}") {*key=format!("integration/{}",task.integration);}
            }
        }
    }
    let mut seen=std::collections::BTreeSet::new();
    order.retain(|key|seen.insert(key.clone()));
    retain_task_order(&mut order,incoming.into_iter());
    ui.data_mut(|d|d.insert_temp(order_id,order.clone()));
    let mut toggled=false;
    for key in order {
        let Some(children)=groups.remove(&key) else {continue;};
        let task=tasks.iter().find(|t|key==format!("integration/{}",t.integration));
        let title=task.map(task_title).unwrap_or_else(||fallback_task_title(&key,&children));
        let command=children.iter().find_map(|r|if let TranscriptRow::Message(id,_)=r {
            app.snapshot.as_ref()?.commands.iter().find(|c|c.id==*id)
        } else {None});
        let complete=task.map(|t|t.progress.status==IntegrationStatus::Integrated)
            .unwrap_or_else(||command.map(|c|matches!(c.state,factory_core::CommandState::Succeeded|factory_core::CommandState::Failed))
                .unwrap_or(!children.is_empty() && children.iter().all(|r|
                    matches!(r,TranscriptRow::Factory(step) if step.completion().0))));
        let fallback_status=command.map(|c|intent_step_command_label(c.state,false).to_owned()).unwrap_or_else(|| {
            if let Some(TranscriptRow::Factory(TimelineStep::Git(git)))=children.first() {
                if git.batch.is_some() {
                    return if git.batch_failed {crate::tr!("Git-Aufrufe beendet · nicht alle mit Exit 0").into()}
                        else {crate::tr!("Git-Aufrufe mit Exit 0 abgeschlossen").into()};
                }
                return match (git.spawn_failed,git.exit_code) {
                    (true,_)=>crate::tr!("Git konnte nicht gestartet werden.").into(),
                    (_,Some(0))=>crate::tr!("Erfolgreich").into(),
                    (_,Some(code))=>format!("Exit {code}"),
                    _=>crate::tr!("Durch Signal beendet").into(),
                };
            }
            if preparing {app.tabs[index].merger_blocker.as_deref().map(blocker_label).unwrap_or(crate::tr!("Integrator wird vorbereitet.")).into()}
            else {crate::tr!("Schritte abgeschlossen").into()}
        });
        let repairing=task.is_some_and(|t|repairing_validation(&t.progress,&children));
        let status=task.map(|task|task.progress.blocker.as_deref().map(blocker_label).unwrap_or_else(||if repairing {
            if task.progress.working {crate::tr!("Validierungsfehler beheben")} else {crate::tr!("Wartet auf den Integrator")}
        } else {progress_status(&task.progress)})).unwrap_or(&fallback_status);
        let failed=task.is_some_and(|t|t.progress.blocker.is_some()) || command.is_some_and(|c|c.state==factory_core::CommandState::Failed) || children.iter().any(|r|
            matches!(r,TranscriptRow::Factory(step) if step.completion().1)
            || matches!(r,TranscriptRow::Factory(TimelineStep::Git(g)) if g.batch_failed));
        use conversation::TaskStatus;
        let state=task.map(|t|progress_task_status(&t.progress)).unwrap_or_else(||
            if complete {if failed {TaskStatus::Failed} else {TaskStatus::Succeeded}}
            else {TaskStatus::Running});
        let color=match state {
            TaskStatus::Succeeded=>crate::app::GREEN,
            TaskStatus::Failed=>crate::app::RED,
            TaskStatus::Waiting=>crate::app::AMBER,
            TaskStatus::Running=>crate::app::BLUE,
        };
        let status=if complete {
            task.and_then(|t|t.progress.commit.as_deref()).map(|commit|
                commit[..commit.len().min(12)].to_owned())
                .unwrap_or_default()
        } else {status.to_owned()};
        let status=if complete && task.is_none() {String::new()} else {status};
        let expanded_id=egui::Id::new(("integrator-task",project,&key));
        let mut expanded=ui.data(|d|d.get_temp::<bool>(expanded_id)).unwrap_or_else(||
            children.iter().any(|r|matches!(r,TranscriptRow::Question(q) if crate::model::needs_answer(q))));
        let response=conversation::task_status_header(ui,&title,&status,color,expanded,
            Some(state));
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new(("test-integrator-task",project,&key)),response.rect));
        if response.clicked() {
            expanded=!expanded;
            ui.data_mut(|d|d.insert_temp(expanded_id,expanded));
            toggled=true;
        }
        if expanded {ui.scope(|ui| {
          conversation::task_body(ui,true,|ui| {
            if let Some(task)=task {
                let id=task.integration;
                let loaded=ui.data(|d|d.get_temp::<bool>(task_cache_id("task-git-loaded",project,id,intent))).unwrap_or(false);
                let loading=ui.data(|d|d.get_temp::<bool>(task_cache_id("task-git-loading",project,id,intent))).unwrap_or(false);
                let error=ui.data(|d|d.get_temp::<Option<String>>(task_cache_id("task-git-error",project,id,intent))).flatten();
                let next=ui.data(|d|d.get_temp::<Option<u64>>(task_cache_id("task-git-next",project,id,intent))).flatten();
                let older=next.is_some() && ui.link(crate::tr!("Ältere Git-Aufrufe laden")).clicked();
                let retry=error.as_ref().is_some_and(|error|{
                    ui.colored_label(crate::app::RED,error);
                    ui.link(crate::tr!("Erneut versuchen")).clicked()
                });
                if loading {ui.label(crate::tr!("Git-Aufrufe werden geladen …"));}
                else if (!loaded || older) && error.is_none() || retry {
                    ui.data_mut(|d|d.insert_temp(task_cache_id("task-git-loading",project,id,intent),true));
                    app.backend.project_merger_page(project,vec![],if older {next} else {None},Some(id),intent);
                }
            }
            if key=="workspace" {
                if app.tabs[index].merger_blocker.is_some() {blocker(ui,app,index);}
                else {ui.label(crate::tr!("Integrator wird vorbereitet."));}
            }
            let mut shown=std::collections::BTreeSet::new();
            for row in &children {
                if let TranscriptRow::Factory(step)=row {
                    let (_,failed)=step.completion();
                    ui.scope(|ui| {
                        if failed {ui.visuals_mut().hyperlink_color=crate::app::RED;}
                        toggled|=conversation::show_display_row(ui,app,&conversation::DisplayRow::Original(row),false,false);
                    });
                } else if let TranscriptRow::Message(command,_) = row {
                    if !shown.insert(*command) {continue;}
                    let state=app.snapshot.as_ref().and_then(|s|s.commands.iter().find(|c|c.id==*command)).map(|c|c.state);
                    let label=state.map(|s|intent_step_command_label(s,false)).unwrap_or(crate::tr!("Integrator-Auftrag ausführen"));
                    let native=children.iter().filter(|r|matches!(r,TranscriptRow::Message(id,_) if id==command)).cloned().collect::<Vec<_>>();
                    let id=egui::Id::new(("task-agent",command));
                    let mut open=ui.data(|d|d.get_temp::<bool>(id)).unwrap_or_default();
                    let response=conversation::task_header(ui,label,"OpenCode",crate::app::MUTED,open);
                    if response.clicked() {open=!open;ui.data_mut(|d|d.insert_temp(id,open));toggled=true;}
                     if open {
                       conversation::task_body(ui,false,|ui| {
                          for child in conversation::display_rows_with_execution(&native,false,app.snapshot.as_deref()) {
                             toggled|=conversation::show_display_row(ui,app,&child,false,false);
                         }
                       });
                    }
                } else {
                    toggled|=conversation::show_display_row(ui,app,&conversation::DisplayRow::Original(row),false,false);
                }
            }
            if let Some(task)=task.filter(|t|t.progress.status!=IntegrationStatus::Integrated) {
                let retry=repairing_validation(&task.progress,&children);
                let mut pending=Vec::new();
                if retry {pending.push(crate::tr!("Validierung wiederholen"));}
                else if task.progress.status==IntegrationStatus::Queued {pending.push(crate::tr!("Validierung ausführen"));}
                pending.push(crate::tr!("In Factory-Stand übernehmen"));
                for label in pending {
                    ui.colored_label(crate::app::MUTED,label);
                }
            }
          });
        });}
    }
    toggled
}

/// Intent history is a single transcript, not a tree of integration jobs.
fn show_intent_timeline(ui:&mut egui::Ui,app:&mut App,index:usize,rows:&[crate::conversation::TranscriptRow])->bool {
    use crate::conversation::{self,DisplayRow,TranscriptRow};
    let tab=&app.tabs[index];
    let (project,intent)=(tab.project,tab.intent);
    let tasks=tab.merger_tasks.clone();
    for task in tasks {
        let id=task.integration;
        let error=ui.data(|d|d.get_temp::<Option<String>>(task_cache_id("task-git-error",project,id,intent))).flatten();
        let next=ui.data(|d|d.get_temp::<Option<u64>>(task_cache_id("task-git-next",project,id,intent))).flatten();
        if next.is_some() || error.is_some() {
            let loading=ui.data(|d|d.get_temp::<bool>(task_cache_id("task-git-loading",project,id,intent))).unwrap_or(false);
            if let Some(error)=&error {ui.colored_label(crate::app::RED,error);}
            if !loading && ui.link(if error.is_some() {crate::tr!("Erneut versuchen")} else {crate::tr!("Ältere Git-Aufrufe laden")}).clicked() {
                ui.data_mut(|d|d.insert_temp(task_cache_id("task-git-loading",project,id,intent),true));
                app.backend.project_merger_page(project,vec![],next,Some(id),intent);
            }
        }
    }
    let mut toggled=false;
    for row in conversation::display_rows_with_execution(rows,false,app.snapshot.as_deref()) {
        if let DisplayRow::Original(TranscriptRow::Factory(step))=&row {
            toggled|=step.show_compact(ui);
        } else {
            toggled|=conversation::show_display_row(ui,app,&row,false,false);
        }
        let height=conversation::line_height(ui);
        ui.add_space(height);
    }
    if app.tabs[index].merger_blocker.is_some() {blocker(ui,app,index);}
    else if app.tabs[index].merger_preparing {ui.label(crate::tr!("Integrator wird vorbereitet."));}
    toggled
}

pub(crate) fn intent_step_command_label(state:factory_core::CommandState, submission:bool) -> &'static str {
    use factory_core::CommandState::*;
    match (submission,state) {
        (true,Pending)=>crate::tr!("Übergabe des geprüften Stands eingereiht"),
        (true,Accepted)=>crate::tr!("Geprüfter Stand wird an die Factory übergeben"),
        (true,Succeeded)=>crate::tr!("Übergabe des geprüften Stands abgeschlossen"),
        (true,Failed)=>crate::tr!("Übergabe des geprüften Stands fehlgeschlagen"),
        (false,Pending)=>crate::tr!("Integrator-Agent eingereiht"),
        (false,Accepted)=>crate::tr!("Integrator-Agent läuft"),
        (false,Succeeded)=>crate::tr!("Integrator-Agent hat seinen Lauf abgeschlossen"),
        (false,Failed)=>crate::tr!("Integrator-Agent fehlgeschlagen"),
    }
}

pub(crate) fn intent_result(
    state: Option<factory_core::TicketState>,
    integration: Option<&factory_protocol::desktop_reads::IntentIntegration>,
) -> Option<(&'static str, egui::Color32)> {
    use crate::app::{AMBER, GREEN};
    use factory_core::TicketState::*;
    // The Intent owns acceptance; a Git command receipt or a successful validation alone cannot open it.
    match state {
        Some(TargetMainConfirmed) => Some((crate::tr!("In den Factory-Stand integriert und an die Abnahme übergeben."), GREEN)),
        Some(WaitingAcceptance) => Some((crate::tr!("Ergebnis an die Abnahme übergeben."), GREEN)),
        Some(Accepted) => Some((crate::tr!("Intent abgenommen."), GREEN)),
        Some(Cancelled) => Some((crate::tr!("Intent abgebrochen."), AMBER)),
        _ => integration.filter(|i| i.progress.status == IntegrationStatus::Integrated && i.progress.blocker.is_none())
            .map(|_| (crate::tr!("Integration abgeschlossen: im Factory-Stand übernommen."), GREEN)),
    }
}

fn progress_status(progress:&MergerIntegrationProgress) -> &'static str {
    match progress.status {
        IntegrationStatus::Integrated=>crate::tr!("Im Factory-Stand übernommen"),
        IntegrationStatus::Queued if progress.working=>crate::tr!("Factory führt den Git Merge aus"),
        IntegrationStatus::Queued=>crate::tr!("Wartet auf Git Merge"),
        IntegrationStatus::Conflict if progress.working=>crate::tr!("Factory arbeitet am Git-Konflikt"),
        IntegrationStatus::Conflict=>crate::tr!("Wartet auf Bearbeitung des Git-Konflikts"),
        IntegrationStatus::Proposed=>match progress.validation_state.as_deref() {
            Some("running")=>crate::tr!("Validierung läuft"),
            Some("queued")=>crate::tr!("Validierung wartet auf geeigneten Projekt-Runner"),
            Some("succeeded")=>crate::tr!("Validiert · wartet auf Übernahme in den Factory-Stand"),
            Some("failed"|"script_error")=>crate::tr!("Validierung fehlgeschlagen"),
            Some("interrupted")=>crate::tr!("Validierung unterbrochen · wartet auf Wiederholung"),
            _ if progress.working=>crate::tr!("Validierung läuft"),
            _=>crate::tr!("Integrationskandidat wartet auf erfolgreiche Validierung"),
        },
    }
}

pub(crate) fn validation_steps(runs:impl Iterator<Item=std::sync::Arc<factory_protocol::project_checks::Run>>)
    -> impl Iterator<Item=TimelineStep> {
    runs.flat_map(|run| {
        let handoff=(matches!(run.state.as_str(),"failed"|"script_error") && run.finished_ms.is_some()
            && matches!(run.next_action.as_str(),"repair_product"|"repair_scripts"|"repair_integration"))
            .then(||TimelineStep::ValidationHandoff(run.clone()));
        std::iter::once(TimelineStep::Validation(run)).chain(handoff)
    })
}

pub(crate) fn page_controls(ui: &mut egui::Ui, app: &mut App, index: usize) {
    let tab=&app.tabs[index];
    if let Some(error)=&tab.merger_read_error {
        ui.colored_label(crate::app::AMBER,crate::tr!("Projekt-Merger konnte nicht geladen werden: {}",error));
    }
    let project=tab.project;
    let (older,newest)=(tab.merger_git_next,tab.merger_git_before.is_some());
    let task_older=tab.merger_tasks_next;
    let task_newest=tab.merger_tasks_before.is_some();
    if older.is_none() && !newest && task_older.is_none() && !task_newest {return;}
    let blocked=design::offline(app.online);
    let mut page=None;
    let mut tasks_page=None;
    ui.horizontal_wrapped(|ui| {
        if let Some(before)=older {
            if design::button(ui,egui::Button::new(crate::tr!("Ältere Factory-Schritte")),blocked).clicked() {
                page=Some(Some(before));
            }
        }
        if newest && design::button(ui,egui::Button::new(crate::tr!("Neueste Factory-Schritte")),blocked).clicked() {
            page=Some(None);
        }
        if let Some(before)=task_older {
            if design::button(ui,egui::Button::new(crate::tr!("Ältere Integrationen")),blocked).clicked() {
                tasks_page=Some(Some(before));
            }
        }
        if task_newest && design::button(ui,egui::Button::new(crate::tr!("Neueste Integrationen")),blocked).clicked() {
            tasks_page=Some(None);
        }
    });
    if let Some(before)=page {
        app.tabs[index].merger_git_before=before;
        app.tabs[index].merger_git_next=None;
        refresh(app,project);
    }
    if let Some(before)=tasks_page {
        app.tabs[index].merger_tasks_before=before;
        app.tabs[index].merger_tasks_next=None;
        refresh(app,project);
    }
}

use factory_protocol::project_sync::{IntegrationStatus, MergerGitOperation, MergerIntegrationEvent,
    MergerIntegrationProgress, MergerIntegrationStep};

#[derive(Clone)]
pub(crate) enum TimelineStep {
    Validation(std::sync::Arc<factory_protocol::project_checks::Run>),
    ValidationHandoff(std::sync::Arc<factory_protocol::project_checks::Run>),
    Handoff(factory_protocol::project_checks::Handoff),
    Release(factory_protocol::releases::Release),
    NativeScript(std::sync::Arc<factory_core::ArchivedMessage>,usize,u64),
    Git(std::sync::Arc<MergerGitOperation>),
    Integration(std::sync::Arc<MergerIntegrationEvent>),
    Progress(MergerIntegrationProgress),
}

impl TimelineStep {
    fn completion(&self)->(bool,bool) {
        match self {
            Self::Validation(v)=>(v.finished_ms.is_some(),matches!(v.state.as_str(),"failed"|"script_error")),
            Self::Git(g)=>(true,g.spawn_failed || g.exit_code!=Some(0)),
            Self::Progress(p)=>(p.status==IntegrationStatus::Integrated,p.blocker.is_some()),
            Self::Integration(e)=>(true,matches!(e.step,MergerIntegrationStep::Conflict|MergerIntegrationStep::TargetBlocked)),
            _=>(true,false),
        }
    }
    pub(crate) fn order(&self) -> (u64, u8, u64) {
        match self {
            Self::Validation(run)=>(run.queued_ms.unwrap_or(run.started_ms),2,run.integration),
            Self::ValidationHandoff(run)=>(run.finished_ms.unwrap_or(run.started_ms),3,run.integration),
            Self::Handoff(event)=>(event.at_ms,1,event.sequence),
            Self::Release(run)=>(run.started_unix_ms,2,0),
            Self::NativeScript(_,_,time)=>(*time,2,0),
            Self::Git(git)=>(git.started_ms,2,git.sequence),
            Self::Integration(event)=>(event.at_ms,2,event.sequence),
            // Current state is not a historical event with an invented timestamp.
            Self::Progress(progress)=>(u64::MAX,0,progress.integration),
        }
    }

    pub(crate) fn key(&self) -> (u8,String) {
        match self {
            Self::Git(value)=>(0,value.sequence.to_string()),
            Self::Integration(value)=>(1,value.sequence.to_string()),
            Self::Progress(value)=>(2,value.integration.to_string()),
            Self::Validation(value)=>(3,value.id.to_string()),
            Self::ValidationHandoff(value)=>(4,value.id.to_string()),
            Self::Handoff(value)=>(5,value.sequence.to_string()),
            Self::Release(value)=>(6,value.id.to_string()),
            Self::NativeScript(entry,index,_)=>(7,format!("{}/{}",entry.message["id"].as_str().map(str::to_owned)
                .unwrap_or_else(||entry.sequence.to_string()),index)),
        }
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui) -> bool {
        self.show_mode(ui,false)
    }

    fn show_compact(&self,ui:&mut egui::Ui)->bool {
        self.show_mode(ui,true)
    }

    fn show_mode(&self, ui: &mut egui::Ui, compact:bool) -> bool {
        let prefix=if compact {egui_phosphor::regular::FACTORY} else {"Factory"};
        let (title,status,details):(String,String,String)=match self {
            Self::Validation(run)=>{
                if compact {
                    if ui.link(format!("{prefix} · {} #{} · {}",crate::tr!("Integrationsvalidierung"),
                        run.integration,validation_status(&run.state))).clicked() {
                        ui.data_mut(|d|d.insert_temp(script_dialog_id(),run.as_ref().clone()));
                    }
                    return false;
                }
                if crate::conversation::factory_order_block(ui,|ui|crate::conversation::activity_prefix(ui,run.state=="running",|ui|
                    ui.link(format!("Factory · {} #{} · {}",crate::tr!("Integrationsvalidierung"),run.integration,
                        validation_status(&run.state))))).inner.clicked() {
                    ui.data_mut(|d|d.insert_temp(script_dialog_id(),run.as_ref().clone()));
                }
                return false;
            },
            Self::ValidationHandoff(run)=>{
                let title=if compact {format!("{prefix} · #{} · {}",run.integration,crate::tr!("Fehlgeschlagene Validierung reparieren"))}
                    else {format!("#{} · {}",run.integration,crate::tr!("Factory → Integrator: Fehlgeschlagene Validierung reparieren."))};
                if crate::conversation::factory_handoff_block(ui,|ui|ui.link(title)
                    .on_hover_text(crate::tr!("Prüfprotokoll öffnen"))).inner.clicked() {
                    ui.data_mut(|d|d.insert_temp(script_dialog_id(),run.as_ref().clone()));
                }
                return false;
            },
            Self::Handoff(event)=>{
                let text=handoff_label(event.reason);
                crate::conversation::factory_handoff_block(ui,|ui|
                    ui.label(if let Some(integration)=event.integration {format!("#{integration} · {text}")} else {text.into()}));
                return false;
            },
            Self::Release(run)=>return crate::conversation::factory_order_block(ui,|ui|crate::conversation::activity_prefix(ui,
                run.status==factory_protocol::releases::Status::Running,|ui|ui.link(format!("Factory · {} · {}",
                    run.display_tag().unwrap_or("Release"),crate::releases::pill(run.status,run.cancel_requested).0)))).inner.clicked(),
            Self::NativeScript(entry,index,_)=>{
                let Some(tool)=crate::conversation::archived_tool(entry,*index) else {return false;};
                let Some(command)=crate::conversation::project_script_command(tool) else {return false;};
                let state=match crate::conversation::tool_status(tool) {
                    "running"|"streaming"=>validation_status("running"),
                    "pending"=>crate::tr!("Noch nicht gestartet"),
                    "completed"|"success"=>validation_status("succeeded"),
                    "failed"|"error"=>validation_status("failed"),
                    other=>other,
                };
                if crate::conversation::activity_prefix(ui,crate::conversation::tool_running(tool),|ui|
                    ui.link(format!("OpenCode · $ {} · {state}",design::elide_first_line(command,100)))).clicked() {
                    ui.data_mut(|d|d.insert_temp(native_dialog_id(),(entry.clone(),*index)));
                }
                return false;
            },
            Self::Git(git)=>{
                let action=git.arguments.get(if git.arguments.first().is_some_and(|s|s=="-c") {6} else {0});
                let title=match action.map(String::as_str) {
                    Some("merge"|"merge-tree"|"commit-tree")=>crate::tr!("Git Merge").into(),
                    Some(action)=>format!("Git {action}"),
                    None=>"Git".into(),
                };
                let status=match (git.spawn_failed,git.exit_code,action.map(String::as_str)) {
                    (true,_,_)=>crate::tr!("Git konnte nicht gestartet werden.").into(),
                    (_,Some(0),_)=>crate::tr!("Erfolgreich").into(),
                    (_,Some(1),Some("merge-base")) if git.arguments.iter().any(|a|a=="--is-ancestor")=>crate::tr!("Kein Vorfahr (Exit 1)").into(),
                    (_,Some(code),_)=>format!("Exit {code}"),
                    _=>crate::tr!("Durch Signal beendet").into(),
                };
                let details=format!("$ git {}\n{}\n{} · {} ms",
                    git.arguments.iter().map(|a|shell_argument(a)).collect::<Vec<_>>().join(" "),git.directory,
                    git.exit_code.map_or_else(||status.clone(),|code|format!("Exit {code}")),
                    git.finished_ms.saturating_sub(git.started_ms));
                let title=format!("{prefix} · {title} · {status}");
                return crate::conversation::factory_step_log(ui,self.key(),&title,&details,
                    Some(select_git_log(git.sequence,title.clone())));
            }
            Self::Integration(event)=>{
                use MergerIntegrationStep::*;
                let (title,status)=match event.step {
                    Handoff=>(if compact {crate::tr!("Integrator")} else {crate::tr!("Projekt-Merger → Factory")},crate::tr!("Merge-Kandidat zur Validierung übergeben")),
                    FactoryMerged=>(crate::tr!("Git Merge"),crate::tr!("Im Factory-Stand übernommen")),
                    Conflict=>(if compact {crate::tr!("Integrator")} else {crate::tr!("Factory → Projekt-Merger")},crate::tr!("Git-Konflikt auflösen")),
                    TargetConfirmed|TargetBlocked=>(target_title(event.branch.as_deref()),
                        if matches!(event.step,TargetConfirmed) {crate::tr!("Im Zielbranch bestätigt")} else {crate::tr!("Übernahme blockiert")}),
                };
                let mut details=format!("#{} · {}",event.integration,event.commit);
                for text in [event.branch.as_deref(),event.directory.as_deref(),event.blocker.as_deref()].into_iter().flatten() {
                    details.push('\n');
                    details.push_str(text);
                }
                (title.into(),status.into(),details)
            }
            Self::Progress(progress)=>{
                let status=progress_status(progress);
                let reason=match progress.blocker.as_deref() {
                    Some("target_main")|None=>progress.delivery_reason.as_deref(),
                    Some(code)=>Some(blocker_label(code)),
                };
                let mut details=reason.unwrap_or(status).to_owned();
                if let Some(commit)=&progress.commit {details.push_str(&format!("\nCommit: {commit}"));}
                (format!("{} #{}",crate::tr!("Aktueller Integrationsstatus"),progress.integration),
                    if progress.blocker.is_some() {crate::tr!("Blockiert")} else {status}.into(),details)
            }
        };
        crate::conversation::factory_step(ui,self.key(),&format!("{prefix} · {title} · {status}"),&details)
    }
}

fn handoff_label(reason:factory_protocol::project_checks::HandoffReason) -> &'static str {
    use factory_protocol::project_checks::HandoffReason::*;
    match reason {
        ReleaseFailed=>crate::tr!("Factory → Integrator: Fehlgeschlagenes Release untersuchen."),
        EngineerRelease=>crate::tr!("Projekt-Engineer → Factory: Release-Skript ausführen."),
        ScriptChanges=>crate::tr!("Projekt-Engineer → Factory: Skriptänderungen integrieren und validieren."),
        ScriptConflict=>crate::tr!("Projekt-Engineer → Projekt-Merger: Konflikt beim Integrieren der Skriptänderungen auflösen."),
        ValidationRetry=>crate::tr!("Projekt-Engineer → Factory: Validierung nach der Diagnose erneut ausführen."),
        ProductRepair=>crate::tr!("Projekt-Engineer → Projekt-Merger: Fehlgeschlagenen Integrationskandidaten reparieren."),
    }
}

fn script_dialog_id()->egui::Id {egui::Id::new("project-validation-output")}
fn native_dialog_id()->egui::Id {egui::Id::new("project-native-script-output")}

fn select_git_log(sequence:u64,title:String) -> impl FnOnce(&egui::Ui) {
    move |ui| ui.data_mut(|d|d.insert_temp(egui::Id::new("merger-git-log-selected"),(sequence,title)))
}

fn git_log_text(log:&factory_protocol::project_sync::MergerGitLog) -> String {
    let git=&log.operation;
    let result=match (git.spawn_failed,git.exit_code) {
        (true,_)=>crate::tr!("Git konnte nicht gestartet werden.").into(),
        (_,Some(code))=>format!("Exit {code}"),
        _=>crate::tr!("Durch Signal beendet").into(),
    };
    let mut text=format!("$ git {}\n{}\n{result} · {} ms\n",git.arguments.iter().map(|arg|shell_argument(arg)).collect::<Vec<_>>().join(" "),
        git.directory,git.finished_ms.saturating_sub(git.started_ms));
    match (log.stdout.as_deref(),log.stderr.as_deref()) {
        (None,None)=>text.push_str(&format!("\n{}",crate::tr!("Git-Ausgabe wurde damals nicht gespeichert."))),
        (Some(""),Some(""))=>text.push_str(&format!("\n{}",crate::tr!("Keine Git-Ausgabe."))),
        (stdout,stderr)=>for (name,stream) in [("stdout",stdout),("stderr",stderr)] {
            if let Some(stream)=stream.filter(|s|!s.is_empty()) {text.push_str(&format!("\n{name}:\n{stream}"));}
        },
    }
    if log.truncated {text.push_str(&format!("\n… {}",crate::tr!("Git-Ausgabe gekürzt (maximal 64 KiB pro Ausgabestrom).")));}
    text
}

pub(crate) fn load_git_log(ctx:&egui::Context,app:&mut App) {
    let selected=egui::Id::new("merger-git-log-selected");
    let pending=egui::Id::new("merger-git-log-pending");
    type Pending=(u64,String,String);
    let open=ctx.data_mut(|d|d.remove_temp::<(u64,String)>(selected));
    if let Some((id,title,server))=ctx.data(|d|d.get_temp::<Pending>(pending)) {
        let Some(response)=app.responses.remove(&id) else {return;};
        ctx.data_mut(|d|d.remove::<Pending>(pending));
        if app.server==server {
            match response.map_err(|error|error.message).and_then(|value|serde_json::from_value(value).map_err(|error|error.to_string())) {
                Ok(log)=>crate::conversation::open_factory_log_dialog(ctx,title,git_log_text(&log)),
                Err(error)=>app.notice_error(crate::tr!("Git-Log konnte nicht geladen werden: {}",error)),
            }
        }
    }
    if let Some((sequence,title))=open {
        if !app.online {app.notice_error(crate::tr!("Keine Verbindung zur Factory."));return;}
        if let Some(tab)=app.active_tab.checked_sub(1).and_then(|i|app.tabs.get(i)) {
            let id=app.next_request;
            app.next_request+=1;
            app.backend.request(id,"GET".into(),format!("/v1/projects/{}/merger/git/{sequence}",tab.project),serde_json::Value::Null);
            ctx.data_mut(|d|d.insert_temp(pending,(id,title,app.server.clone())));
        }
    }
}

pub(crate) fn load_intent_validation_log(ctx:&egui::Context,app:&mut App) {
    let selected=egui::Id::new("intent-validation-log-selected");
    let pending=egui::Id::new("intent-validation-log-pending");
    let sampled=egui::Id::new("validation-detail-sampled");
    if ctx.data(|d|d.get_temp::<(u64,RequestId,String)>(pending)).is_none() {
        if let Some(run)=ctx.data(|d|d.get_temp::<factory_protocol::project_checks::Run>(script_dialog_id())) {
            let last=ctx.data(|d|d.get_temp::<(RequestId,std::time::Instant)>(sampled));
            let due=last.is_none_or(|(id,at)|id!=run.id || at.elapsed().as_secs()>=3);
            if due && app.online {
                let id=app.next_request;app.next_request+=1;
                app.backend.request(id,"GET".into(),format!("/v1/projects/{}/validations?run={}",run.project,run.id),serde_json::Value::Null);
                ctx.data_mut(|d| {
                    d.insert_temp(pending,(id,run.id,app.server.clone()));
                    d.insert_temp(sampled,(run.id,std::time::Instant::now()));
                });
            }
        }
    }
    if let Some(run)=ctx.data_mut(|d|d.remove_temp::<RequestId>(selected)) {
        if let Some(tab)=app.active_tab.checked_sub(1).and_then(|i|app.tabs.get(i)) {
            if app.online {
                let id=app.next_request;
                app.next_request+=1;
                app.backend.request(id,"GET".into(),format!("/v1/projects/{}/validations?run={run}",tab.project),serde_json::Value::Null);
                ctx.data_mut(|d|d.insert_temp(pending,(id,run,app.server.clone())));
            } else {
                app.notice_error(crate::tr!("Keine Verbindung zur Factory."));
            }
        }
    }
    let Some((id,run,server))=ctx.data(|d|d.get_temp::<(u64,RequestId,String)>(pending)) else {return;};
    let Some(response)=app.responses.remove(&id) else {return;};
    ctx.data_mut(|d|d.remove::<(u64,RequestId,String)>(pending));
    if server!=app.server {return;}
    let result=response.map_err(|error|error.message).and_then(|value| {
        serde_json::from_value::<Vec<factory_protocol::project_checks::Run>>(value)
            .map_err(|error|error.to_string())?.into_iter().find(|row|row.id==run)
            .ok_or_else(||crate::tr!("Validierungslauf nicht gefunden.").into())
    });
    match result {
        Ok(run)=>ctx.data_mut(|d|d.insert_temp(script_dialog_id(),run)),
        Err(error)=>app.notice_error(crate::tr!("Validierungslog konnte nicht geladen werden: {}",error)),
    }
}

pub(crate) fn show_script_dialog(ctx:&egui::Context,app:&App) {
    show_native_dialog(ctx,app);
    let Some(cached)=ctx.data(|d|d.get_temp::<factory_protocol::project_checks::Run>(script_dialog_id())) else {return;};
    let tab=app.active_tab.checked_sub(1).and_then(|i|app.tabs.get(i));
    let observed=tab.filter(|tab|tab.project==cached.project).and_then(|tab|if tab.merger {
        tab.merger_validations.iter().find(|r|r.id==cached.id).map(|r|r.as_ref())
    } else {
        app.releases.overviews.get(&cached.project)?.validations.iter().find(|r|r.id==cached.id)
    });
    let mut run=observed.unwrap_or(&cached).clone();
    if run.log.is_empty() {run.log=cached.log.clone();}
    let state=validation_status(&run.state);
    let size=crate::design::dialog_content_size(ctx.content_rect().size());
    let modal=egui::Modal::new(script_dialog_id().with(run.id))
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx,|ui| {
            ui.set_width(size.x.min(1050.0));
            let close=design::dialog_header(ui,&format!("{} #{}",crate::tr!("Integrationsvalidierung"),run.integration)).clicked();
            ui.label(format!("{state} · {}",validation_action(&run.next_action)));
            if !app.online {ui.label(crate::tr!("Keine Verbindung zur Factory."));}
            ui.separator();
            egui::Frame::new().fill(egui::Color32::BLACK).inner_margin(10).show(ui,|ui| {
                let height=(size.y-ui.min_rect().height()-88.0).max(24.0);
                egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height)
                    .auto_shrink([false,false]).stick_to_bottom(run.state=="running")
                    .scroll_source(egui::scroll_area::ScrollSource {drag:false,..Default::default()})
                    .show(ui,|ui| {
                        let runner=run.runner.map(|id|id.to_string()).unwrap_or_else(||crate::tr!("Noch kein Runner").into());
                        let exit=run.exit_code.map(|code|code.to_string()).unwrap_or_else(||"—".into());
                        let details=format!("$ bash .factory/validate.sh\nCommit: {}\nRunner: {runner}\nExit: {exit}\n\n{}",run.commit,run.log);
                         crate::conversation::activity_prefix(ui,run.state=="running",|ui|
                             ui.add(egui::Label::new(egui::RichText::new(details).monospace()).wrap().selectable(true)));
                    });
            });
            close
        });
    let close=modal.inner || modal.should_close();
    ctx.data_mut(|d|if close {d.remove::<factory_protocol::project_checks::Run>(script_dialog_id());}
        else if observed.is_some() && (cached.state!=run.state || cached.log!=run.log || cached.next_action!=run.next_action) {
            d.insert_temp(script_dialog_id(),run.clone());
        });
}

fn show_native_dialog(ctx:&egui::Context,app:&App) {
    type Selection=(std::sync::Arc<factory_core::ArchivedMessage>,usize);
    let Some((cached,index))=ctx.data(|d|d.get_temp::<Selection>(native_dialog_id())) else {return;};
    let tab=app.active_tab.checked_sub(1).and_then(|i|app.tabs.get(i));
    let current=cached.message["id"].as_str().and_then(|id|tab?.archives.values().flatten()
        .filter(|entry|entry.message["id"]==id && crate::conversation::archived_tool(entry,index).is_some())
        .max_by_key(|entry|entry.sequence)).unwrap_or(&cached);
    let Some(tool)=crate::conversation::archived_tool(current,index) else {return;};
    let size=design::dialog_content_size(ctx.content_rect().size());
    let modal=egui::Modal::new(native_dialog_id())
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx,|ui| {
            ui.set_width(size.x.min(1050.0));
            let close=design::dialog_header(ui,crate::tr!("OpenCode-Skriptlog")).clicked();
            if !app.online {ui.label(crate::tr!("Keine Verbindung zur Factory."));}
            ui.separator();
            egui::ScrollArea::vertical().max_height((size.y-80.0).max(24.0)).auto_shrink([false,false])
                .stick_to_bottom(matches!(crate::conversation::tool_status(tool),"running"|"streaming"))
                .show(ui,|ui|crate::conversation::tool_row(ui,tool));
            close
        });
    let close=modal.inner || modal.should_close();
    if close {ctx.data_mut(|d|d.remove::<Selection>(native_dialog_id()));}
    else if !std::sync::Arc::ptr_eq(current,&cached) {
        ctx.data_mut(|d|d.insert_temp(native_dialog_id(),(current.clone(),index)));
    }
}

pub(crate) fn validation_status(state:&str) -> &str {
    match state {
        "queued"=>crate::tr!("Wartet auf Runner"),
        "running"=>crate::tr!("In Ausführung"),
        "succeeded"=>crate::tr!("Erfolgreich"),
        "interrupted"=>crate::tr!("Wird erneut ausgeführt"),
        "failed"|"script_error"=>crate::tr!("Fehlgeschlagen"),
        other=>other,
    }
}

pub(crate) fn validation_action(action:&str) -> &str {
    match action {
        "waiting_runner"=>crate::tr!("Wartet auf geeigneten Projekt-Runner"),
        "running"=>crate::tr!("Validierung läuft"),
        "validated"=>crate::tr!("Validierung erfolgreich"),
        "rechecked"=>crate::tr!("Durch neueren Validierungslauf ersetzt"),
        "repair_product"|"repair_scripts"=>crate::tr!("Integrator repariert die fehlgeschlagene Validierung"),
        "repair_integration"=>crate::tr!("Integrator integriert die Skriptreparatur"),
        "runner_reconnect"=>crate::tr!("Runner-Verbindung unterbrochen; Validierung wird erneut ausgeführt"),
        "validation_failed"=>crate::tr!("Validierung fehlgeschlagen"),
        "diagnosing"=>crate::tr!("Wartet auf den Integrator"),
        other=>other,
    }
}

fn target_title(branch: Option<&str>) -> &'static str {
    if matches!(branch, Some("main")) {crate::tr!("Integration in main")}
    else {crate::tr!("Integration in Zielbranch")}
}

#[cfg(test)]
mod tests {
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
            level: factory_protocol::TaskHistoryLevel::Success, command_id: None, factory_order: None,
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
        let title = format!("{} · Git Merge abgeschlossen", crate::model::timestamp(5));
        assert!(dialog[header + 1..].iter().any(|line| line == &title), "{dialog:?}");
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
}
