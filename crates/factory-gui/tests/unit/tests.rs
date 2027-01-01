pub(crate) fn shape_text(shape: &egui::epaint::Shape, text: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(value) => text.push(value.galley.job.text.clone()),
        egui::epaint::Shape::Vec(shapes) => {
            for shape in shapes {
                shape_text(shape, text);
            }
        }
        _ => {}
    }
}

pub(crate) fn frame_input(size: egui::Vec2, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    }
}

pub(crate) fn shell_frame(
    app: &mut App,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let ctx = app.backend.context().clone();
    ctx.run(frame_input(size, events), |ctx| app.draw_shell(ctx))
}

pub(crate) fn frame_text(output: &egui::FullOutput) -> Vec<String> {
    let mut text = Vec::new();
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    text
}

pub(crate) fn project_fixture() -> (App, ProjectId) {
    let app = fixture();
    let project = app.settings.project.unwrap();
    (app, project)
}

impl App {
    pub(crate) fn fixture_snapshot_mut(&mut self) -> &mut Snapshot {
        Arc::make_mut(self.snapshot.as_mut().unwrap())
    }

    pub(crate) fn fixture_without_questions(&mut self) -> &mut Snapshot {
        let snapshot = self.fixture_snapshot_mut();
        snapshot.questions.clear();
        snapshot
    }
}

pub(crate) fn fixture_chat(
    project_id: ProjectId,
    root: Option<CommandId>,
) -> factory_protocol::directs::Direct {
    factory_protocol::directs::Direct {
        id: CommandId::new(),
        project_id,
        state: factory_protocol::directs::DirectState::Open,
        created_unix_ms: 1,
        root_command_id: root,
        current_command_id: root,
        stream_id: None,
        reference: None,
        selection: None,
        preparation_failed: false,
        release_agent: false,
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
    }
}

pub(crate) fn fixture_runner_chat(
    project: ProjectId,
    command: &factory_core::RunnerCommand,
    root: Option<CommandId>,
) -> factory_protocol::directs::Direct {
    let mut chat = fixture_chat(project, root);
    chat.stream_id = Some(command.stream_id);
    chat.selection = Some(factory_protocol::directs::DirectSelection {
        reasoning: Default::default(),
        runner_id: command.runner_id,
        model: None,
        optional_mcps: None,
    });
    chat
}

include!("tests/click_events.rs");
include!("tests/composer_controls_and_offline_shell.rs");
include!("tests/log_is_reachable_without_a_connection_and_stays_open_on_connection_loss.rs");
include!("tests/pending_delivery_and_intent_input.rs");
include!("tests/factory_session_prompt_stays_visible_when_takeover_is_unavailable.rs");
include!("tests/discussion_footer.rs");
include!("tests/open_session_prompt_uses_the_task_editor_and_submits_a_manual_turn.rs");
include!("tests/session_prompt_delivery.rs");
include!("tests/restored_chat_drafts_only_reuse_the_identity_of_their_exact_pending_submission.rs");
include!("tests/engineer_and_release_sessions.rs");
include!("tests/runner_failures_remain_in_diagnostics_after_successful_factory_polls.rs");
include!("tests/local_factory_progress_and_connections.rs");
include!("tests/intent_history_opens_the_exact_routing_run.rs");
include!("tests/overview_navigation.rs");
include!("tests/reopening_drafts_reconciles_server_revisions.rs");
include!("tests/sidebar_shows_only_intent_drafts_and_working_agents.rs");
include!("tests/agent_cleanup_and_activity_lists.rs");
include!("tests/agents_menu_counter.rs");
include!("tests/session_intent_actions_confirm_in_compact_dialogs_before_sending.rs");
include!("tests/project_creation_wizard.rs");
include!("tests/ticket_numbers_use_overview_pills_are_searchable_and_never_change_the_prompt.rs");
include!("tests/global_header_and_tabs.rs");
include!("tests/header_status_is_flat_until_hover_and_opens_connection_overview.rs");
include!("tests/agent_sessions_and_execution_tabs.rs");
include!("tests/task_composer_has_attachments_above_prompt_and_fixed_footer_actions.rs");
include!("tests/clipboard_image_composer.rs");
include!("tests/task_list_actions.rs");
include!("tests/intent_details_show_clickable_images_above_the_prompt_and_icons_in_settings.rs");
include!("tests/intent_phase_tabs.rs");
include!("tests/intent_integrator_uses_one_project_task_with_its_owned_native_history.rs");
include!("tests/task_tabs_show_project_counts_active_selection_and_separate_lists.rs");
include!("tests/session_lists_and_draft_loading.rs");
include!("tests/queueing_a_draft_updates_the_list_without_waiting_for_a_snapshot.rs");
include!("tests/navigation_and_page_rendering.rs");
include!("tests/sidebar_scrollbar_fills_panel_edges_without_moving_menu_content.rs");
include!("tests/intent_and_project_management.rs");
include!("tests/project_settings_keep_general_and_limit_drafts_without_runner_mapping.rs");
include!("tests/project_and_device_administration.rs");
include!("tests/failed_intent_can_be_requeued_from_its_dialog_without_duplicate_writes.rs");
include!("tests/question_controls_and_answers.rs");
include!(
    "tests/opencode_places_historical_questions_before_implementation_in_continuation_archives.rs"
);
include!("tests/intent_results_and_transcript_interactions.rs");
include!("tests/opencode_long_factory_prompt_keeps_manual_scroll_position.rs");
