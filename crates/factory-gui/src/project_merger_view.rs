//! A logical project tab, independent of the worker's current native session.
use crate::{app::App, backend::Failure, design};
use factory_core::{CommandId, ProjectId, RequestId};
use factory_protocol::project_sync::MergerView;
use std::time::{Duration, Instant};

fn supported(app: &App) -> bool {
    app.snapshot.as_ref().is_some_and(|s| {
        crate::model::server_supports(s, factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY)
    })
}

pub(crate) fn open(app: &mut App, project: ProjectId) {
    if let Some(index) = app
        .tabs
        .iter()
        .position(|t| t.merger && t.project == project)
    {
        app.active_tab = index + 1;
    } else {
        let key = app
            .snapshot
            .as_ref()
            .and_then(|s| s.projects.iter().find(|p| p.id == project))
            .map(|p| {
                if p.key.is_empty() {
                    p.name.clone()
                } else {
                    p.key.clone()
                }
            })
            .unwrap_or_default();
        app.push_session_tab(project, CommandId::new(), format!("{key} Integrator"), None);
        let tab = app.tabs.last_mut().expect("new Merger tab");
        tab.merger = true;
        tab.awaiting_session = true;
        tab.merger_draft = app
            .settings
            .merger_drafts
            .iter()
            .find(|d| d.server == app.server && d.project == project)
            .map(|d| d.prompt.clone())
            .unwrap_or_default();
    }
    if supported(app) {
        refresh(app, project);
    }
}

fn refresh(app: &mut App, project: ProjectId) {
    let Some(tab) = app
        .tabs
        .iter_mut()
        .find(|tab| tab.merger && tab.project == project)
    else {
        return;
    };
    if tab.merger_reading {
        return;
    }
    tab.merger_reading = true;
    tab.merger_poll = Instant::now();
    let before = tab.merger_git_before;
    let tasks_before = tab.merger_tasks_before;
    app.backend
        .project_merger_tasks(project, requests(app, project), before, tasks_before);
}

pub(crate) fn refresh_after_cleanup(app: &mut App) {
    let projects: Vec<_> = app
        .tabs
        .iter()
        .filter(|tab| tab.merger)
        .map(|tab| tab.project)
        .collect();
    for project in projects {
        if let Some(tab) = app
            .tabs
            .iter_mut()
            .find(|tab| tab.merger && tab.project == project)
        {
            tab.merger_git_before = None;
            tab.merger_tasks_before = None;
        }
        refresh(app, project);
    }
}

pub(crate) fn open_validation(app: &mut App, project: ProjectId, integration: u64) {
    app.backend.context().data_mut(|d| {
        d.insert_temp(
            egui::Id::new("validation-log-project"),
            (project, integration),
        )
    });
    if let Some(tab) = app
        .tabs
        .iter_mut()
        .find(|t| t.merger && t.project == project)
    {
        tab.merger_git_before = None;
        tab.merger_git_next = None;
    }
    open(app, project);
}

pub(crate) fn receive(app: &mut App, project: ProjectId, result: Result<MergerView, Failure>) {
    let Some(index) = app
        .tabs
        .iter()
        .position(|t| t.merger && t.project == project)
    else {
        return;
    };
    match result {
        Ok(view) => {
            if let Some(integration) = view.git_integration {
                if view.cleared_through_ms != app.tabs[index].merger_cleared_through_ms {
                    return;
                }
                let ctx = app.backend.context();
                ctx.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("task-git-loading", project, integration)),
                        false,
                    );
                    d.insert_temp(
                        egui::Id::new(("task-git-loaded", project, integration)),
                        true,
                    );
                    d.insert_temp(
                        egui::Id::new(("task-git-next", project, integration)),
                        view.git_next_before,
                    );
                });
                for git in view.git_operations {
                    if !app.tabs[index]
                        .merger_git
                        .iter()
                        .any(|g| g.sequence == git.sequence)
                    {
                        app.tabs[index].merger_git.push(std::sync::Arc::new(git));
                    }
                }
                for event in view.integration_events {
                    if !app.tabs[index]
                        .merger_events
                        .iter()
                        .any(|e| e.sequence == event.sequence)
                    {
                        app.tabs[index]
                            .merger_events
                            .push(std::sync::Arc::new(event));
                    }
                }
                return;
            }
            if view.cleared_through_ms > app.tabs[index].merger_cleared_through_ms {
                app.backend.context().data_mut(|d| {
                    d.remove::<Vec<String>>(egui::Id::new(("integrator-task-order", project)));
                });
                let old = &mut app.tabs[index];
                let mut tab =
                    App::new_session_tab(project, CommandId::new(), old.title.clone(), None);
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
            app.tabs[index].merger_reading = false;
            app.tabs[index].merger_poll = Instant::now();
            app.tabs[index].merger_read_error = None;
            let focus = app
                .backend
                .context()
                .data(|d| d.get_temp::<(ProjectId, u64)>(egui::Id::new("validation-log-project")));
            if let Some((_, integration)) =
                focus.filter(|(owner, _)| *owner == project && view.git_before.is_none())
            {
                if let Some(run) = view
                    .validations
                    .iter()
                    .filter(|run| run.integration == integration)
                    .max_by_key(|run| run.started_ms)
                {
                    app.backend.context().data_mut(|d| {
                        d.remove::<(ProjectId, u64)>(egui::Id::new("validation-log-project"));
                        d.insert_temp(script_dialog_id(), run.clone());
                    });
                }
            }
            let before = app.settings.merger_submissions.len();
            app.settings.merger_submissions.retain(|submission| {
                if submission.server != app.server || submission.project != project {
                    return true;
                }
                match view
                    .prompts
                    .iter()
                    .find(|p| p.request == submission.request)
                {
                    Some(p) => {
                        !(p.finished
                            && p.root.is_some()
                            && view.root.is_some()
                            && p.root != view.root)
                    }
                    None => app
                        .settings
                        .pending
                        .iter()
                        .any(|r| r.id == submission.local_request && r.server == app.server),
                }
            });
            app.settings_dirty |= before != app.settings.merger_submissions.len();
            for assignment in &view.prompts {
                if let Some(submission) = app.settings.merger_submissions.iter_mut().find(|s| {
                    s.server == app.server
                        && s.project == project
                        && s.request == assignment.request
                }) {
                    if submission.command != assignment.command {
                        submission.command = assignment.command;
                        app.settings_dirty = true;
                    }
                }
            }
            app.tabs[index].merger_blocker = view.blocker;
            app.tabs[index].merger_preparing = view.preparing;
            if let Some(root) = view.root {
                if app.tabs[index].root != root {
                    let old = &mut app.tabs[index];
                    let mut tab = App::new_session_tab(project, root, old.title.clone(), None);
                    tab.merger = true;
                    tab.merger_draft = std::mem::take(&mut old.merger_draft);
                    tab.merger_prompt_request = old.merger_prompt_request;
                    tab.merger_sent_prompt = old.merger_sent_prompt.take();
                    tab.merger_git_before = old.merger_git_before;
                    tab.merger_tasks_before = old.merger_tasks_before;
                    tab.merger_tasks_next = old.merger_tasks_next;
                    tab.merger_cleared_through_ms = old.merger_cleared_through_ms;
                    tab.merger_preparing = old.merger_preparing;
                    tab.merger_blocker = old.merger_blocker.take();
                    tab.merger_git = std::mem::take(&mut old.merger_git);
                    tab.merger_events = std::mem::take(&mut old.merger_events);
                    tab.merger_handoffs = std::mem::take(&mut old.merger_handoffs);
                    tab.merger_validations = std::mem::take(&mut old.merger_validations);
                    tab.merger_git_next = old.merger_git_next;
                    tab.merger_integration = old.merger_integration.take();
                    tab.merger_tasks = std::mem::take(&mut old.merger_tasks);
                    app.tabs[index] = tab;
                }
                app.tabs[index].awaiting_session = false;
                app.backend.session_context(root, None);
            }
            if app.tabs[index].merger_git_before == view.git_before
                && app.tabs[index].merger_tasks_before == view.tasks_before
            {
                app.tabs[index].merger_tasks_next = view.tasks_next_before;
                for git in view.git_operations {
                    if !app.tabs[index]
                        .merger_git
                        .iter()
                        .any(|g| g.sequence == git.sequence)
                    {
                        app.tabs[index].merger_git.push(std::sync::Arc::new(git));
                    }
                }
                for event in view.integration_events {
                    if !app.tabs[index]
                        .merger_events
                        .iter()
                        .any(|e| e.sequence == event.sequence)
                    {
                        app.tabs[index]
                            .merger_events
                            .push(std::sync::Arc::new(event));
                    }
                }
                for handoff in view.handoffs {
                    if !app.tabs[index]
                        .merger_handoffs
                        .iter()
                        .any(|h| h.sequence == handoff.sequence)
                    {
                        app.tabs[index].merger_handoffs.push(handoff);
                    }
                }
                for run in view.validations {
                    if let Some(old) = app.tabs[index]
                        .merger_validations
                        .iter_mut()
                        .find(|r| r.id == run.id)
                    {
                        *old = std::sync::Arc::new(run);
                    } else {
                        app.tabs[index]
                            .merger_validations
                            .push(std::sync::Arc::new(run));
                    }
                }
                app.tabs[index].merger_integration = view.integration_progress;
                for task in view.tasks {
                    let old = app.tabs[index]
                        .merger_tasks
                        .iter_mut()
                        .find(|t| t.integration == task.integration);
                    let changed = old.as_ref().is_none_or(|old| {
                        old.progress.status != task.progress.status
                            || old.progress.commit != task.progress.commit
                            || old.progress.working != task.progress.working
                    });
                    if changed {
                        app.backend.context().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(("task-git-loaded", project, task.integration)),
                                false,
                            );
                            d.insert_temp(
                                egui::Id::new(("task-git-error", project, task.integration)),
                                None::<String>,
                            );
                        });
                    }
                    if let Some(old) = old {
                        *old = task;
                    } else {
                        app.tabs[index].merger_tasks.push(task);
                    }
                }
                app.tabs[index].merger_git_next = view.git_next_before;
            }
        }
        Err(error) => {
            app.tabs[index].merger_reading = false;
            app.tabs[index].merger_poll = Instant::now();
            if app.tabs[index].merger_read_error.as_deref() != Some(&error.message) {
                app.action_errors
                    .push((crate::overview::now_ms(), error.message.clone()));
                if app.action_errors.len() > 50 {
                    app.action_errors.remove(0);
                }
                app.notice_error(crate::tr!(
                    "Projekt-Merger konnte nicht geladen werden: {}",
                    error.message
                ));
            }
            app.tabs[index].merger_read_error = Some(error.message);
        }
    }
}

fn task_cache_id(
    name: &str,
    project: ProjectId,
    integration: u64,
    intent: Option<factory_core::TicketId>,
) -> egui::Id {
    intent.map_or_else(
        || egui::Id::new((name, project, integration)),
        |intent| egui::Id::new((name, project, integration, intent)),
    )
}

pub(crate) fn receive_task(
    app: &mut App,
    project: ProjectId,
    integration: u64,
    intent: Option<factory_core::TicketId>,
    result: Result<MergerView, Failure>,
) {
    let ctx = app.backend.context();
    ctx.data_mut(|d| {
        d.insert_temp(
            task_cache_id("task-git-loading", project, integration, intent),
            false,
        );
        d.insert_temp(
            task_cache_id("task-git-error", project, integration, intent),
            result.as_ref().err().map(|e| e.message.clone()),
        );
    });
    if let (Some(intent), Ok(view)) = (intent, &result) {
        ctx.data_mut(|d| {
            d.insert_temp(
                task_cache_id("task-git-loaded", project, integration, Some(intent)),
                true,
            );
            d.insert_temp(
                task_cache_id("task-git-next", project, integration, Some(intent)),
                view.git_next_before,
            );
        });
        for tab in app.tabs.iter_mut().filter(|tab| {
            tab.project == project
                && tab.intent == Some(intent)
                && tab
                    .merger_tasks
                    .iter()
                    .any(|task| task.integration == integration)
        }) {
            merge_journal(tab, view);
        }
    }
    if intent.is_none() && result.is_ok() {
        receive(app, project, result);
    }
}

fn merge_journal(tab: &mut crate::app::SessionTab, view: &MergerView) {
    for git in &view.git_operations {
        if !tab.merger_git.iter().any(|g| g.sequence == git.sequence) {
            tab.merger_git.push(std::sync::Arc::new(git.clone()));
        }
    }
    for event in &view.integration_events {
        if !tab
            .merger_events
            .iter()
            .any(|e| e.sequence == event.sequence)
        {
            tab.merger_events.push(std::sync::Arc::new(event.clone()));
        }
    }
}

/// Reuse the project Integrator's model and renderer, never the Intent event log.
pub(crate) fn prepare_intent(app: &mut App, index: usize) {
    let Some(view) = app.tabs[index]
        .intent
        .and_then(|id| app.intent_integrations.get(&id))
        .and_then(|integration| integration.timeline.as_ref())
        .cloned()
    else {
        return;
    };
    let tab = &mut app.tabs[index];
    if tab
        .merger_tasks
        .iter()
        .map(|task| task.integration)
        .collect::<Vec<_>>()
        != view
            .tasks
            .iter()
            .map(|task| task.integration)
            .collect::<Vec<_>>()
    {
        tab.merger_git.clear();
        tab.merger_events.clear();
    }
    for task in &view.tasks {
        if tab
            .merger_tasks
            .iter()
            .find(|old| old.integration == task.integration)
            .is_some_and(|old| {
                old.progress.status != task.progress.status
                    || old.progress.commit != task.progress.commit
                    || old.progress.working != task.progress.working
            })
        {
            app.backend.context().data_mut(|d| {
                d.insert_temp(
                    task_cache_id("task-git-loaded", tab.project, task.integration, tab.intent),
                    false,
                );
                d.insert_temp(
                    task_cache_id("task-git-error", tab.project, task.integration, tab.intent),
                    None::<String>,
                );
            });
        }
    }
    tab.merger_tasks = view.tasks.clone();
    tab.merger_preparing = view.preparing;
    tab.merger_blocker = view.blocker.clone();
    tab.merger_validations = view
        .validations
        .iter()
        .cloned()
        .map(std::sync::Arc::new)
        .collect();
    tab.merger_handoffs = view.handoffs.clone();
    for task in &view.tasks {
        app.backend.context().data_mut(|d| {
            if !d
                .get_temp::<bool>(task_cache_id(
                    "task-git-loaded",
                    tab.project,
                    task.integration,
                    tab.intent,
                ))
                .unwrap_or(false)
            {
                d.insert_temp(
                    task_cache_id("task-git-next", tab.project, task.integration, tab.intent),
                    view.git_next_before,
                );
            }
        });
    }
    merge_journal(tab, &view);
}

pub(crate) fn tick(app: &mut App) {
    if !app.online {
        return;
    }
    let Some(index) = app
        .active_tab
        .checked_sub(1)
        .filter(|i| *i < app.tabs.len())
    else {
        return;
    };
    if !app.tabs[index].merger {
        return;
    }
    if !supported(app) {
        app.tabs[index].merger_blocker = Some("server_upgrade".into());
        return;
    }
    if let Some(id) = app.tabs[index].merger_prompt_request {
        if let Some(result) = app.responses.get(&id) {
            if result.is_ok() {
                if app.tabs[index].merger_sent_prompt.as_deref()
                    == Some(app.tabs[index].merger_draft.as_str())
                {
                    app.tabs[index].merger_draft.clear();
                    let project = app.tabs[index].project;
                    app.settings
                        .merger_drafts
                        .retain(|d| d.server != app.server || d.project != project);
                    app.settings_dirty = true;
                }
                app.notice(crate::tr!("Prompt für den Projekt-Merger eingereiht."));
            } else if matches!(result,Err(error) if !error.uncertain) {
                app.settings
                    .merger_submissions
                    .retain(|s| s.local_request != id || s.server != app.server);
                app.settings_dirty = true;
            }
            app.tabs[index].merger_prompt_request = None;
            app.tabs[index].merger_sent_prompt = None;
        }
    }
    let interval = if app.tabs[index].merger_read_error.is_some() {
        10
    } else {
        3
    };
    if !app.tabs[index].merger_reading {
        let at = app.tabs[index].merger_poll + Duration::from_secs(interval);
        if at <= Instant::now() {
            refresh(app, app.tabs[index].project);
        } else {
            app.schedule_tick(at);
        }
    }
}

fn requests(app: &App, project: ProjectId) -> Vec<RequestId> {
    app.settings
        .merger_submissions
        .iter()
        .filter(|s| s.server == app.server && s.project == project)
        .take(16)
        .map(|s| s.request)
        .collect()
}

pub(crate) fn pending_entries(
    app: &mut App,
    index: usize,
) -> std::collections::BTreeMap<u64, (crate::conversation::SubmittedPrompt, egui::Color32)> {
    let tab = &app.tabs[index];
    let project = tab.project;
    let archived = tab
        .archives
        .values()
        .flatten()
        .filter_map(|m| m.message["id"].as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let before = app.settings.merger_submissions.len();
    app.settings.merger_submissions.retain(|s| {
        s.server != app.server
            || s.project != project
            || !s
                .command
                .is_some_and(|c| archived.contains(factory_core::agent_message_id(c).as_str()))
    });
    app.settings_dirty |= before != app.settings.merger_submissions.len();
    app.settings
        .merger_submissions
        .iter()
        .filter(|s| s.server == app.server && s.project == project)
        .map(|s| {
            let rejected = app
                .responses
                .get(&s.local_request)
                .is_some_and(|r| matches!(r,Err(e) if !e.uncertain));
            (
                s.local_request,
                (
                    crate::conversation::SubmittedPrompt::new(
                        &s.prompt,
                        std::iter::empty::<&str>(),
                    ),
                    if rejected {
                        crate::app::RED
                    } else {
                        crate::conversation::PENDING_PROMPT_MARKER
                    },
                ),
            )
        })
        .collect()
}

pub(crate) fn blocker(ui: &mut egui::Ui, app: &mut App, index: usize) {
    let Some(code) = app.tabs[index].merger_blocker.clone() else {
        return;
    };
    ui.label(blocker_label(&code));
    if matches!(code.as_str(), "workspace_failed" | "prompt_unconfirmed") {
        let label = if code == "workspace_failed" {
            crate::tr!("Merger-Vorbereitung erneut starten")
        } else {
            crate::tr!("Prüfen und bei fehlender Zustellung erneut senden")
        };
        if design::button(ui, egui::Button::new(label), design::offline(app.online)).clicked() {
            let project = app.tabs[index].project;
            app.write(
                label,
                "POST",
                format!("/v1/projects/{project}/merger/retry"),
                serde_json::json!(RequestId::new()),
            );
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

use factory_protocol::project_sync::{
    IntegrationStatus, MergerGitOperation, MergerIntegrationEvent, MergerIntegrationProgress,
    MergerIntegrationStep,
};

#[derive(Clone)]
pub(crate) enum TimelineStep {
    Validation(std::sync::Arc<factory_protocol::project_checks::Run>),
    ValidationHandoff(std::sync::Arc<factory_protocol::project_checks::Run>),
    Handoff(factory_protocol::project_checks::Handoff),
    Release(factory_protocol::releases::Release),
    NativeScript(std::sync::Arc<factory_core::ArchivedMessage>, usize, u64),
    Git(std::sync::Arc<MergerGitOperation>),
    Integration(std::sync::Arc<MergerIntegrationEvent>),
    Progress(MergerIntegrationProgress),
}

#[cfg(test)]
#[path = "../tests/unit/project_merger_view/tests.rs"]
mod tests;

#[path = "project_merger_view/tasks.rs"]
mod tasks;
#[path = "project_merger_view/timeline.rs"]
mod timeline;
#[cfg(test)]
use tasks::fallback_task_title;
pub(crate) use tasks::intent_result;
pub(crate) use tasks::page_controls;
use tasks::progress_status;
#[cfg(test)]
use tasks::progress_task_status;
#[cfg(test)]
use tasks::retain_task_order;
#[cfg(test)]
use tasks::row_owner;
use tasks::shell_argument;
pub(crate) use tasks::show_tasks;
#[cfg(test)]
use tasks::task_title;
pub(crate) use tasks::timeline_steps;
#[cfg(test)]
pub(crate) use tasks::validation_steps;
pub(crate) use timeline::load_git_log;
pub(crate) use timeline::load_intent_validation_log;
use timeline::script_dialog_id;
pub(crate) use timeline::show_script_dialog;
#[cfg(test)]
pub(crate) use timeline::validation_action;
#[cfg(test)]
pub(crate) use timeline::validation_status;
