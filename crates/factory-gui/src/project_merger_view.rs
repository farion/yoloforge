//! A logical project tab, independent of the worker's current native session.
use crate::{app::App,backend::Failure,design};
use factory_core::{ProjectId,CommandId,RequestId};
use factory_protocol::project_sync::{MergerView,MergerPrompt};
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
        app.push_session_tab(project,CommandId::new(),format!("{key} Merger"),None);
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
    app.backend.project_merger(project,requests(app,project),before);
}

pub(crate) fn open_validation(app:&mut App,project:ProjectId) {
    app.backend.context().data_mut(|d|d.insert_temp(egui::Id::new("validation-log-project"),project));
    if let Some(tab)=app.tabs.iter_mut().find(|t|t.merger && t.project==project) {
        tab.merger_git_before=None;
        tab.merger_git_next=None;
    }
    open(app,project);
}

pub(crate) fn receive(app: &mut App, project: ProjectId, result: Result<MergerView,Failure>) {
    let Some(index)=app.tabs.iter().position(|t|t.merger && t.project==project) else {return;};
    app.tabs[index].merger_reading=false;
    app.tabs[index].merger_poll=Instant::now();
    match result {
        Ok(view)=>{
            app.tabs[index].merger_read_error=None;
            let focus=app.backend.context().data(|d|d.get_temp::<ProjectId>(egui::Id::new("validation-log-project")));
            if focus==Some(project) {
                if let Some(run)=view.validations.iter().max_by_key(|run|run.started_ms) {
                    app.backend.context().data_mut(|d|{
                        d.remove::<ProjectId>(egui::Id::new("validation-log-project"));
                        d.insert_temp(egui::Id::new("validation-log-run"),run.id);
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
                    tab.merger_preparing=old.merger_preparing;
                    tab.merger_blocker=old.merger_blocker.take();
                    tab.merger_git=std::mem::take(&mut old.merger_git);
                    tab.merger_events=std::mem::take(&mut old.merger_events);
                    tab.merger_validations=std::mem::take(&mut old.merger_validations);
                    tab.merger_git_next=old.merger_git_next;
                    tab.merger_integration=old.merger_integration.take();
                    app.tabs[index]=tab;
                }
                app.tabs[index].awaiting_session=false;
                app.backend.session_context(root,None);
            }
            if app.tabs[index].merger_git_before==view.git_before {
                app.tabs[index].merger_git=view.git_operations.into_iter().map(std::sync::Arc::new).collect();
                app.tabs[index].merger_events=view.integration_events.into_iter().map(std::sync::Arc::new).collect();
                app.tabs[index].merger_validations=view.validations.into_iter().map(std::sync::Arc::new).collect();
                app.tabs[index].merger_integration=view.integration_progress;
                app.tabs[index].merger_git_next=view.git_next_before;
            }
        },
        Err(error)=>{
            if app.tabs[index].merger_read_error.as_deref()!=Some(&error.message) {
                app.action_errors.push((crate::overview::now_ms(),error.message.clone()));
                if app.action_errors.len()>50 {app.action_errors.remove(0);}
                app.notice_error(crate::tr!("Projekt-Merger konnte nicht geladen werden: {}",error.message));
            }
            app.tabs[index].merger_read_error=Some(error.message);
        },
    }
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

pub(crate) fn composer(ui: &mut egui::Ui, app: &mut App, index: usize, footer: &mut crate::dialogs::SessionPromptFooter) -> Option<u64> {
    let compatible=supported(app);
    let tab=&mut app.tabs[index];
    let project=tab.project;
    let pending=tab.merger_prompt_request.is_some();
    let full=app.settings.merger_submissions.iter().filter(|s|s.server==app.server && s.project==project).count()>=16;
    let blocked=design::offline(app.online).or((!compatible).then_some(
        crate::tr!("Factory und GUI für den Factory-internen Merger gemeinsam aktualisieren."))).or(design::pending(pending))
        .or(full.then_some(crate::tr!("Zuerst die bereits eingereichten Merger-Prompts verarbeiten lassen.")));
    let empty=tab.merger_draft.trim().is_empty();
    let ((changed,enter),send)=crate::dialogs::session_prompt_bar(ui,tab.root,footer,blocked
        .or(empty.then_some(crate::tr!("Bitte zuerst einen Prompt eingeben."))),|ui| {
            let (response,enter)=design::task_prompt_with_history(ui,&mut tab.merger_draft,3,&[]);
            (response.changed(),enter)
        });
    if changed {
        let prompt=tab.merger_draft.clone();
        app.settings.merger_drafts.retain(|d|d.server!=app.server || d.project!=project);
        if !prompt.is_empty() {
            app.settings.merger_drafts.push(crate::persistence::MergerDraft {server:app.server.clone(),project,prompt});
        }
        app.settings_dirty=true;
    }
    if (send.clicked() || enter) && blocked.is_none() && !app.tabs[index].merger_draft.trim().is_empty() {
        let input=MergerPrompt {request_id:RequestId::new(),prompt:app.tabs[index].merger_draft.clone()};
        let expected=app.next_request;
        app.settings.merger_submissions.push(crate::persistence::MergerSubmission {
            server:app.server.clone(),project,local_request:expected,request:input.request_id,prompt:input.prompt.clone(),command:None,
        });
        let id=app.write(crate::tr!("Projekt-Merger unterstützen"),"POST",
            format!("/v1/projects/{project}/merger/prompt"),serde_json::json!(input));
        app.tabs[index].merger_prompt_request=Some(id);
        app.tabs[index].merger_sent_prompt=Some(app.tabs[index].merger_draft.clone());
        debug_assert_eq!(id,expected);
        return Some(id);
    }
    None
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
        "execution_idle"=>crate::tr!("OpenCode ist ohne bestätigten Abschluss inaktiv. Im Merger-Tab mit einem Prompt fortsetzen."),
        "opencode_unavailable"=>crate::tr!("Die Factory kann OpenCode nicht erreichen. Factory-Log und Modellzugang prüfen; automatischer Wiederholungsversuch folgt."),
        "archive_failed"=>crate::tr!("Der Merger-Verlauf konnte nicht gespeichert werden. Factory-Speicher und Log prüfen."),
        "git_failed"=>crate::tr!("Git-Integration fehlgeschlagen. Factory-Log und Git-Speicher prüfen; automatischer Wiederholungsversuch folgt."),
        "worker_missing"=>crate::tr!("Der bestehende Merger muss vor der Factory-Übernahme geprüft werden. Arbeitsstand und Verlauf bleiben erhalten."),
        "model_missing"=>crate::tr!("Merger-Modell oder Zugang nicht bereit. In Settings → Default-Modelle und Provider prüfen."),
        "factory_state"=>crate::tr!("Zuerst den Factory-Stand in Synchronisation klären."),
        "paused"=>crate::tr!("Projekt pausiert. Im Projektmenü die Verarbeitung fortsetzen."),
        "agent_failed"=>crate::tr!("Vorherigen Merge im Projekt-Merger-Tab fortsetzen. Sein Arbeitsstand bleibt erhalten."),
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
    let progress=tab.merger_integration.as_ref().filter(|progress| {
        progress.status!=IntegrationStatus::Integrated || !tab.merger_events.iter().any(|event|event.integration==progress.integration
            && matches!(event.step,MergerIntegrationStep::FactoryMerged))
    });
    tab.merger_git.iter().cloned().map(TimelineStep::Git)
        .chain(tab.merger_validations.iter().cloned().map(TimelineStep::Validation))
        .chain(tab.merger_events.iter().cloned().map(TimelineStep::Integration))
        .chain(progress.cloned().map(TimelineStep::Progress)).collect()
}

pub(crate) fn page_controls(ui: &mut egui::Ui, app: &mut App, index: usize) {
    let tab=&app.tabs[index];
    if let Some(error)=&tab.merger_read_error {
        ui.colored_label(crate::app::AMBER,crate::tr!("Projekt-Merger konnte nicht geladen werden: {}",error));
    }
    let project=tab.project;
    let (older,newest)=(tab.merger_git_next,tab.merger_git_before.is_some());
    if older.is_none() && !newest {return;}
    let blocked=design::offline(app.online);
    let mut page=None;
    ui.horizontal_wrapped(|ui| {
        if let Some(before)=older {
            if design::button(ui,egui::Button::new(crate::tr!("Ältere Factory-Schritte")),blocked).clicked() {
                page=Some(Some(before));
            }
        }
        if newest && design::button(ui,egui::Button::new(crate::tr!("Neueste Factory-Schritte")),blocked).clicked() {
            page=Some(None);
        }
    });
    if let Some(before)=page {
        app.tabs[index].merger_git_before=before;
        app.tabs[index].merger_git_next=None;
        refresh(app,project);
    }
}

use factory_protocol::project_sync::{IntegrationStatus, MergerGitOperation, MergerIntegrationEvent,
    MergerIntegrationProgress, MergerIntegrationStep};

#[derive(Clone)]
pub(crate) enum TimelineStep {
    Validation(std::sync::Arc<factory_protocol::project_checks::Run>),
    Git(std::sync::Arc<MergerGitOperation>),
    Integration(std::sync::Arc<MergerIntegrationEvent>),
    Progress(MergerIntegrationProgress),
}

impl TimelineStep {
    pub(crate) fn order(&self) -> (u64, u64) {
        match self {
            Self::Validation(run)=>(run.started_ms,run.integration),
            Self::Git(git)=>(git.started_ms,git.sequence),
            Self::Integration(event)=>(event.at_ms,event.sequence),
            // Current state is not a historical event with an invented timestamp.
            Self::Progress(progress)=>(u64::MAX,progress.integration),
        }
    }

    pub(crate) fn key(&self) -> (u8,String) {
        match self {
            Self::Git(value)=>(0,value.sequence.to_string()),
            Self::Integration(value)=>(1,value.sequence.to_string()),
            Self::Progress(value)=>(2,value.integration.to_string()),
            Self::Validation(value)=>(3,value.id.to_string()),
        }
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui) -> bool {
        let (title,status,details)=match self {
            Self::Validation(run)=>{
                let runner=run.runner.map(|id|id.to_string()).unwrap_or_else(||crate::tr!("Noch kein Runner").into());
                let duration=run.finished_ms.map(|end|format!("{} ms",end.saturating_sub(run.started_ms)))
                    .unwrap_or_else(||if run.state=="running" {
                        format!("{} ms",crate::overview::now_ms().saturating_sub(run.started_ms))
                    } else {crate::tr!("Noch nicht gestartet").into()});
                let details=format!("$ bash .factory/validate.sh\nCommit: {}\nRunner: {}\n{} · Exit: {}\n{}\n\n{}",
                    run.commit,runner,duration,run.exit_code.map(|code|code.to_string()).unwrap_or_else(||"—".into()),
                    validation_action(&run.next_action),run.log);
                (crate::tr!("Integrationsvalidierung").into(),validation_status(&run.state).into(),details)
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
                (title,status,details)
            }
            Self::Integration(event)=>{
                use MergerIntegrationStep::*;
                let (title,status)=match event.step {
                    Handoff=>(crate::tr!("Merger-Übergabe"),crate::tr!("Ergebnis an Factory übergeben")),
                    FactoryMerged=>(crate::tr!("Git Merge"),crate::tr!("Im Factory-Stand übernommen")),
                    Conflict=>(crate::tr!("Git Merge"),crate::tr!("Merge-Konflikt erkannt")),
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
                let (title,status)=match progress.status {
                    IntegrationStatus::Integrated=>(crate::tr!("Git Merge"),crate::tr!("Im Factory-Stand übernommen")),
                    IntegrationStatus::Proposed=>(crate::tr!("Git Merge"),crate::tr!("Integrationskandidat wartet auf erfolgreiche Validierung")),
                    IntegrationStatus::Queued=>(crate::tr!("Git Merge"),if progress.working {crate::tr!("Factory führt den Git Merge aus")}
                        else {crate::tr!("Factory übernimmt automatisch")}),
                    IntegrationStatus::Conflict=>(crate::tr!("Git Merge"),crate::tr!("Factory bereitet den Merger vor oder führt ihn aus")),
                };
                let reason=match progress.blocker.as_deref() {
                    Some("target_main")|None=>progress.delivery_reason.as_deref(),
                    Some(code)=>Some(blocker_label(code)),
                };
                (title.into(),if progress.blocker.is_some() {crate::tr!("Blockiert")} else {status}.into(),
                    format!("#{} · {}",progress.integration,reason.unwrap_or(status)))
            }
        };
        let focus=matches!(self,Self::Validation(run) if ui.data(|d|
            d.get_temp::<RequestId>(egui::Id::new("validation-log-run")))==Some(run.id));
        if focus {ui.data_mut(|d|d.remove::<RequestId>(egui::Id::new("validation-log-run")));}
        crate::conversation::factory_step_expanded(ui,self.key(),&format!("Factory · {title} · {status}"),&details,
            false,focus)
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
        "repair_product"=>crate::tr!("Merger repariert den Produktfehler"),
        "repair_integration"=>crate::tr!("Merger integriert die Skriptreparatur"),
        "repair_scripts"=>crate::tr!("Projekt-Engineer prüft und repariert das Validierungsskript"),
        "runner_reconnect"=>crate::tr!("Runner-Verbindung unterbrochen; Validierung wird erneut ausgeführt"),
        "diagnosing"=>crate::tr!("Projekt-Engineer untersucht den Ausführungsfehler"),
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
    fn validation_steps_have_their_own_identity_and_show_real_script_output() {
        let run=factory_protocol::project_checks::Run {id:RequestId::new(),integration:7,
            project:ProjectId::new(),commit:"a".repeat(40),state:"failed".into(),runner:None,
            started_ms:10,finished_ms:Some(20),exit_code:Some(1),
            log:"test unit::actual_product_contract ... FAILED".into(),engineer:None,
            next_action:"repair_product".into()};
        let step=TimelineStep::Validation(std::sync::Arc::new(run.clone()));
        assert_eq!(step.order(),(10,7));
        assert_eq!(step.key(),(3,run.id.to_string()));
        assert_eq!(validation_status(&run.state),crate::tr!("Fehlgeschlagen"));
        assert_eq!(validation_action(&run.next_action),crate::tr!("Merger repariert den Produktfehler"));
        assert_ne!(step.key(),TimelineStep::Progress(MergerIntegrationProgress {
            integration:7,status:IntegrationStatus::Proposed,branch:None,target_confirmed:false,
            working:false,blocker:None,delivery_reason:None}).key());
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
        // The direct log action must reopen a previously collapsed script block.
        ctx.data_mut(|d|d.insert_temp(egui::Id::new("validation-log-run"),run.id));
        let _=ctx.run(egui::RawInput {time:Some(1.0),..Default::default()},|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{step.show(ui);});
        });
        let output=ctx.run(egui::RawInput {time:Some(2.0),..Default::default()},|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{step.show(ui);});
        });
        let mut text=Vec::new();
        for value in &output.shapes {collect(&value.shape,&mut text);}
        assert!(text.iter().any(|text|text.contains(&run.log)),"{text:?}");
    }
    #[test]
    fn long_validation_log_opens_without_a_transcript_discard_loop() {
        let mut app=crate::tests::fixture();
        let project=app.settings.project.unwrap();
        open_validation(&mut app,project);
        let root=app.snapshot.as_ref().unwrap().commands[0].id;
        let run=factory_protocol::project_checks::Run {id:RequestId::new(),integration:7,
            project,commit:"a".repeat(40),state:"running".into(),runner:None,
            started_ms:10,finished_ms:None,exit_code:None,
            log:"Compiling factory-runner: checking validation output\n".repeat(4000),
            engineer:None,next_action:"running".into()};
        receive(&mut app,project,Ok(MergerView {root:Some(root),validations:vec![run],..Default::default()}));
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
        assert!(!app.tabs[0].follow,"opening the log must stop the parent transcript from chasing its end");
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
            sequence:39,integration:Some(5),started_ms:100,finished_ms:101,directory:"/factory/repo".into(),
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
            target_confirmed:false,working:false,blocker:Some("target_main".into()),delivery_reason:Some("Ziel-Runner starten".into())};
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
        assert_eq!(app.tabs[0].title,"RUFL Merger");
        assert_eq!(app.tabs[0].merger_draft,"Bitte Konflikt prüfen");
        let first=CommandId::new();
        receive(&mut app,project,Ok(MergerView {root:Some(first),..Default::default()}));
        let second=CommandId::new();
        receive(&mut app,project,Ok(MergerView {root:Some(second),..Default::default()}));
        assert_eq!(app.tabs.len(),1);
        assert_eq!(app.tabs[0].root,second);
        assert_eq!(app.tabs[0].merger_draft,"Bitte Konflikt prüfen");
        assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()),"RUFL Merger");
    }

    #[test]
    fn merger_composer_is_visible_with_a_concrete_blocker_in_small_and_large_windows() {
        for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,900.0)] {
            let mut app=crate::tests::fixture();
            let project=app.settings.project.unwrap();
            open(&mut app,project);
            app.tabs[0].merger_blocker=Some("model_missing".into());
            let root=app.tabs[0].root;
            let ctx=app.backend.context().clone();
            for _ in 0..3 {
                let _=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    ..Default::default()},|ctx|app.draw_shell(ctx));
            }
            let button=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit",root)))).unwrap();
            assert!(egui::Rect::from_min_size(egui::Pos2::ZERO,size).contains_rect(button));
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
