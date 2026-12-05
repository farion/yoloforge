//! A logical project tab, independent of the worker's current native session.
use crate::{app::App,backend::Failure,design};
use factory_core::{ProjectId,CommandId,RequestId};
use factory_protocol::project_sync::{MergerView,MergerPrompt};
use std::time::{Instant,Duration};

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
    app.backend.project_merger(project,requests(app,project));
}

pub(crate) fn receive(app: &mut App, project: ProjectId, result: Result<MergerView,Failure>) {
    let Some(index)=app.tabs.iter().position(|t|t.merger && t.project==project) else {return;};
    match result {
        Ok(view)=>{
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
            if let Some(root)=view.root {
                if app.tabs[index].root!=root {
                    let old=&mut app.tabs[index];
                    let mut tab=App::new_session_tab(project,root,old.title.clone(),None);
                    tab.merger=true;
                    tab.merger_draft=std::mem::take(&mut old.merger_draft);
                    tab.merger_prompt_request=old.merger_prompt_request;
                    tab.merger_sent_prompt=old.merger_sent_prompt.take();
                    app.tabs[index]=tab;
                }
                app.tabs[index].awaiting_session=false;
                app.backend.session_context(root,None);
            }
        },
        Err(error)=>{
            app.action_errors.push((crate::overview::now_ms(),error.message));
            if app.action_errors.len()>50 {app.action_errors.remove(0);}
            app.notice_error(crate::tr!("Projekt-Merger konnte nicht geladen werden. Verbindung und Factory-Worker prüfen."));
        },
    }
}

pub(crate) fn tick(app: &mut App) {
    if !app.online {return;}
    let Some(index)=app.active_tab.checked_sub(1).filter(|i|*i<app.tabs.len()) else {return;};
    if !app.tabs[index].merger {return;}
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
    if app.tabs[index].merger_poll.elapsed()>=Duration::from_secs(3) {
        app.tabs[index].merger_poll=Instant::now();
        let project=app.tabs[index].project;
        app.backend.project_merger(project,requests(app,project));
    }
}

pub(crate) fn composer(ui: &mut egui::Ui, app: &mut App, index: usize, footer: &mut crate::dialogs::SessionPromptFooter) -> Option<u64> {
    let tab=&mut app.tabs[index];
    let project=tab.project;
    let pending=tab.merger_prompt_request.is_some();
    let full=app.settings.merger_submissions.iter().filter(|s|s.server==app.server && s.project==project).count()>=16;
    let blocked=design::offline(app.online).or(design::pending(pending))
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
    let label=match code.as_str() {
        "worker_missing"=>crate::tr!("Factory-Merger-Worker fehlt. Factory mit installiertem factory-runner starten."),
        "model_missing"=>crate::tr!("Merger-Modell oder Zugang nicht bereit. In Settings → Default-Modelle und Provider prüfen."),
        "factory_state"=>crate::tr!("Zuerst den Factory-Stand in Synchronisation klären."),
        "paused"=>crate::tr!("Projekt pausiert. Im Projektmenü die Verarbeitung fortsetzen."),
        "agent_failed"=>crate::tr!("Vorherigen Merge im Projekt-Merger-Tab fortsetzen. Sein Arbeitsstand bleibt erhalten."),
        "busy"=>crate::tr!("Der Projekt-Merger wartet auf seinen Arbeitsbereich oder einen freien Merge-Slot."),
        _=>crate::tr!("Merger-Arbeitsbereich nicht bereit. Worker-Log prüfen und Vorbereitung erneut starten."),
    };
    ui.label(label);
    if code=="workspace_failed" && design::button(ui,egui::Button::new(crate::tr!("Merger-Vorbereitung erneut starten")),
        design::offline(app.online)).clicked() {
        let project=app.tabs[index].project;
        app.write(crate::tr!("Merger-Vorbereitung erneut starten"),"POST",
            format!("/v1/projects/{project}/merger/retry"),serde_json::json!(RequestId::new()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
