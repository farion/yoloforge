//! Initial publication waits for the document's data, then its actual tail layout.
use super::*;

pub(super) fn merge_page<T: PartialEq>(
    entries: &mut BTreeMap<u64, T>,
    page: impl Iterator<Item = (u64, T)>,
) -> bool {
    let mut changed = false;
    for (sequence, value) in page {
        if entries.get(&sequence) != Some(&value) {
            entries.insert(sequence, value);
            changed = true;
        }
    }
    changed
}

pub(super) fn ready(app: &mut App, index: usize, state: &State) -> bool {
    let id = app.tabs[index].intent.unwrap();
    let context = app.indexed_contexts.contains(&id);
    if !context
        && app.online
        && !app.intent_context_errors.contains_key(&id)
        && app.intent_context_pending.insert(id)
    {
        app.backend.intent_context(id, None);
    }
    let mut sources = state
        .commands
        .values()
        .filter(|c| c.kind == CommandKind::RunAgent && c.state != CommandState::Pending)
        .collect::<Vec<_>>();
    sources.sort_by_key(|c| (c.created_unix_ms, c.id));
    if let Some(before) = app.intent_context_next.get(&id).copied() {
        if app.online
            && !app.intent_context_errors.contains_key(&id)
            && app.intent_context_pending.insert(id)
        {
            app.backend.intent_context(id, Some(before));
        }
    }
    let tab = &mut app.tabs[index];
    let required = &sources[..];
    if app.online && context {
        for command in required {
            if tab.initialized.contains(&command.id) && !tab.older_cursors.contains_key(&command.id)
                || tab.loading.contains_key(&command.id)
                || tab.archive_errors.contains_key(&command.id)
                || tab.loading.len() >= 4
            {
                continue;
            }
            let request = app.next_request;
            app.next_request += 1;
            let mode = tab
                .older_cursors
                .get(&command.id)
                .map(|before| ArchiveRead::Older(Some(*before)))
                .unwrap_or(ArchiveRead::Latest);
            tab.loading.insert(command.id, (request, mode));
            app.backend.archive(command.id, mode, request, false);
        }
    }
    let archives_ready = required
        .iter()
        .all(|c| tab.initialized.contains(&c.id) && !tab.older_cursors.contains_key(&c.id));
    let settings_ready = tab.intent_settings.value.is_some() || tab.intent_settings.error.is_some();
    let questions = pending_questions(app, index, state);
    for q in &questions {
        app.load_question_details_for_tab(index, q, false);
    }
    context
        && state.payload.value.is_some()
        && state.inputs_loaded
        && state.events_loaded
        && !app.intent_context_next.contains_key(&id)
        && !app.intent_context_pending.contains(&id)
        && state.next_input.is_none()
        && state.next_event.is_none()
        && !state.input_read.is_pending()
        && !state.event_read.is_pending()
        && settings_ready
        && archives_ready
        && questions.is_empty()
}

fn pending_questions(app: &App, index: usize, state: &State) -> Vec<Question> {
    let id = app.tabs[index].intent.unwrap();
    app.snapshot
        .as_deref()
        .map(|snapshot| {
            snapshot
                .questions
                .iter()
                .filter(|q| {
                    question_blocks_prompt(q)
                        && (state
                            .commands
                            .get(&q.command_id)
                            .is_some_and(|c| q.session_id == c.session_id())
                            || app
                                .ticket_for_view(snapshot, id)
                                .is_some_and(|ticket| intent_clarification(q, ticket)))
                })
                .filter(|q| {
                    question_metadata_only(q)
                        && !app.tabs[index]
                            .question_details
                            .get(&q.id)
                            .is_some_and(|full| {
                                full.update_seq == q.update_seq
                                    && full.state == q.state
                                    && !question_metadata_only(full)
                            })
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

pub(super) fn show_loading(ui: &mut egui::Ui, app: &mut App, index: usize, state: &mut State) {
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-intent-history-visible"), false));
    let id = app.tabs[index].intent.unwrap();
    if !app.online {
        ui.colored_label(MUTED, crate::tr!("Keine Verbindung zur Factory."));
        return;
    }
    if !app.indexed_contexts.contains(&id) || app.intent_context_errors.contains_key(&id) {
        if app.intent_context_errors.contains_key(&id) {
            crate::intent_details_view::context_read(ui, app, id);
        } else {
            crate::skeleton::show(ui, crate::skeleton::Kind::Conversation);
        }
        return;
    }
    if app.tabs[index].question_details_failed {
        conversation::factory_error(
            ui,
            crate::tr!("Frage konnte nicht geladen werden. Bitte erneut versuchen."),
        );
        if ui.button(crate::tr!("Erneut versuchen")).clicked() {
            let questions = pending_questions(app, index, state);
            for q in questions {
                app.load_question_details_for_tab(index, &q, true);
            }
        }
        return;
    }
    let errors = [
        state.input_read.error.clone(),
        state.event_read.error.clone(),
        state.payload.error.clone(),
    ];
    let archives = app.tabs[index].archive_errors.clone();
    if errors.iter().all(Option::is_none) && archives.is_empty() {
        crate::skeleton::show(ui, crate::skeleton::Kind::Conversation);
        return;
    }
    // A failed dependency is an actionable error, never an endless skeleton or
    // a partly published transcript. Retry through the original readers.
    for (part, error) in errors
        .into_iter()
        .enumerate()
        .filter_map(|(part, e)| e.map(|e| (part, e)))
    {
        conversation::factory_error(ui, &error);
        if ui.button(crate::tr!("Erneut versuchen")).clicked() {
            state.retry_read(app, id, part);
        }
    }
    for (command, error) in archives {
        archive_error(ui, app, index, command, &error, |tab| {
            tab.older_cursors
                .get(&command)
                .map(|before| ArchiveRead::Older(Some(*before)))
                .unwrap_or(ArchiveRead::Latest)
        });
    }
}
