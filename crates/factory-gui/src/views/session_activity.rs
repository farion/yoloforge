use super::*;

impl App {
    pub(super) fn session_prompt_state(
        &self,
        project: ProjectId,
        root: CommandId,
        prompt_blocked: bool,
    ) -> SessionPromptState {
        let manual = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.manual_sessions.contains(&root));
        let chat = self.snapshot.as_ref().is_some_and(|s| {
            server_supports(s, SESSION_CHAT_CAPABILITY)
                && (manual || can_take_over_session(s, project, root))
        });
        let discussion = manual.then(|| self.discussion_ticket(root)).flatten();
        let reopen = self.completed_prompt_ticket(root);
        let reopening = self
            .tabs
            .iter()
            .any(|tab| tab.root == root && tab.discussion_after.is_some());
        let native_queue = self.native_prompt_queue(root);
        let finishing_factory_turn = !chat
            && manual
            && !native_queue
            && self.snapshot.as_ref().is_some_and(|s| {
                s.commands.iter().any(|c| {
                    c.session_root() == root
                        && matches!(c.state, CommandState::Pending | CommandState::Accepted)
                        && c.agent_spec
                            .as_ref()
                            .is_some_and(|spec| !spec.manual_turn && !spec.discussion)
                })
            });
        // Keep drafts accessible while the Factory turn finishes. Questions
        // retain their dedicated answer editor instead of a competing composer.
        let show_composer = reopen.is_some() || reopening || chat || manual && !prompt_blocked;
        let send_blocked = if reopening {
            Some(crate::tr!("Warte, bis die Diskussion gestartet ist."))
        } else if prompt_blocked {
            Some(crate::tr!(
                "Beantworte zuerst die offene Frage in dieser Session."
            ))
        } else if let Some((ticket, implementation)) = reopen {
            let (action, capability) = if implementation {
                ("implementation-prompt", IMPLEMENTATION_PROMPT_CAPABILITY)
            } else {
                ("discussion-prompt", DISCUSSION_PROMPT_CAPABILITY)
            };
            design::incompatible(
                !self
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| server_supports(s, capability)),
            )
            .or(design::pending(self.settings.pending.iter().any(|r| {
                r.server == self.server && r.path == format!("/v1/tasks/{ticket}/{action}")
            })))
        } else if native_queue || chat && discussion.is_none() {
            self.session_chat_blocker(root)
        } else {
            (!self.manual_session_idle(root))
                .then_some(crate::tr!("In dieser Session läuft noch ein Auftrag."))
        };
        let state_blocked = self.snapshot.as_ref().and_then(|s| {
            let intent = self.tabs.iter().find(|tab| tab.root == root).and_then(|tab| tab.intent);
            s.tickets.iter().find(|t| intent == Some(t.id) ||
                t.execution_command.is_some_and(|id| s.commands.iter().any(|c| c.id == id && c.session_root() == root)))
        }).and_then(|t| {
            if t.status.blocks_implementation_prompt() {
                Some(crate::tr!("Während Review oder Integration kann der Implementer keine Prompts annehmen."))
            } else if reopen.is_none() && !t.status.permits("prompt") && !t.status.permits("manual")
                && !t.status.permits("answer") {
                Some(crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."))
            } else { None }
        });
        SessionPromptState {
            show_composer,
            send_blocked: send_blocked.or(state_blocked),
            finishing_factory_turn,
        }
    }

    pub(crate) fn session_execution_details(
        &self,
        execution: Option<&RunnerCommand>,
        selection: Option<&factory_protocol::directs::DirectSelection>,
        project: ProjectId,
    ) -> String {
        self.session_footer_details(execution, selection, project, None)
    }

    pub(super) fn session_footer_details(
        &self,
        execution: Option<&RunnerCommand>,
        selection: Option<&factory_protocol::directs::DirectSelection>,
        project: ProjectId,
        status: Option<&str>,
    ) -> String {
        let catalog = self
            .models
            .factory
            .value
            .as_ref()
            .map_or(&[][..], |settings| settings.accesses.as_slice());
        let model = execution
            .and_then(|c| {
                self.snapshot
                    .as_ref()?
                    .session_models
                    .get(&c.session_root())
            })
            .map(|model| {
                let preference = execution.and_then(|c| {
                    self.snapshot
                        .as_ref()?
                        .session_reasoning
                        .get(&c.session_root())
                });
                let fallback = execution
                    .and_then(|c| c.agent_spec.as_ref())
                    .and_then(|spec| spec.profile.reasoning_variant.as_deref());
                let mut reasoning = preference.map_or_else(
                    || {
                        fallback.map_or(Reasoning::ModelDefault, |id| Reasoning::Variant {
                            id: id.into(),
                        })
                    },
                    |value| {
                        crate::model_settings::effective_reasoning(
                            self,
                            project,
                            "implementer",
                            value,
                        )
                    },
                );
                crate::model_settings::normalize_reasoning(catalog, Some(model), &mut reasoning);
                crate::model_settings::execution_label(catalog, model, reasoning.variant())
            })
            .or_else(|| {
                execution
                    .and_then(|c| c.agent_spec.as_ref())
                    .filter(|spec| !spec.profile.model_id.is_empty())
                    .map(|spec| {
                        let model = factory_protocol::models::ModelSelection {
                            access_id: spec.profile.provider_id.clone(),
                            model_id: spec.profile.model_id.clone(),
                        };
                        crate::model_settings::execution_label(
                            catalog,
                            &model,
                            spec.profile.reasoning_variant.as_deref(),
                        )
                    })
            })
            .or_else(|| {
                selection.and_then(|selection| {
                    selection
                        .model
                        .as_ref()
                        .or_else(|| crate::model_settings::effective_implementer(self, project))
                        .or_else(|| {
                            self.models
                                .factory
                                .value
                                .as_ref()
                                .and_then(|settings| settings.default_model.as_ref())
                        })
                        .map(|model| {
                            let mut reasoning = crate::model_settings::effective_reasoning(
                                self,
                                project,
                                "implementer",
                                &selection.reasoning,
                            );
                            crate::model_settings::normalize_reasoning(
                                catalog,
                                Some(model),
                                &mut reasoning,
                            );
                            crate::model_settings::execution_label(
                                catalog,
                                model,
                                reasoning.variant(),
                            )
                        })
                        .or_else(|| {
                            self.snapshot
                                .as_ref()?
                                .projects
                                .iter()
                                .find(|p| p.id == project)
                                .and_then(|p| {
                                    crate::overview::card_model_label(&p.profile, catalog)
                                })
                        })
                })
            });
        let runner = execution
            .map(|c| c.runner_id)
            .or_else(|| selection.map(|selection| selection.runner_id))
            .and_then(|id| self.snapshot.as_ref()?.runners.iter().find(|r| r.id == id));
        let actor = if execution.is_some_and(|c| c.runner_id.to_string() == FACTORY_EXECUTOR_ID) {
            Some("Factory".into())
        } else {
            runner.map(|r| r.name.clone())
        };
        let actor = actor.filter(|name| {
            !status.is_some_and(|label| {
                label.ends_with(&format!(": {name}"))
                    || label.ends_with(&format!(": {}", crate::runner_status::marked(name)))
            })
        });
        model
            .into_iter()
            .chain(actor)
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub(super) fn session_working<'a>(
        &self,
        index: usize,
        active_questions: impl IntoIterator<Item = &'a Question>,
    ) -> bool {
        self.session_working_for(index, active_questions, None)
    }

    pub(crate) fn session_working_for<'a>(
        &self,
        index: usize,
        active_questions: impl IntoIterator<Item = &'a Question>,
        execution: Option<&RunnerCommand>,
    ) -> bool {
        let tab = &self.tabs[index];
        let Some(s) = self.snapshot.as_ref() else {
            return false;
        };
        let unified = crate::intent_history_view::enabled(self, index);
        let selected = if unified {
            None
        } else {
            tab.selected_execution
        };
        let mut answer_pending = false;
        for q in active_questions {
            if selected.is_some_and(|id| q.command_id != id) {
                continue;
            }
            let pending = self.question_answer_pending(q) || q.state == QuestionState::AnswerQueued;
            if needs_answer(q) && !question_under_automation(q) && !pending {
                return false;
            }
            answer_pending |= pending;
        }
        if self.session_prompt_pending(index) || tab.discussion_after.is_some() {
            return true;
        }
        if tab
            .direct_id
            .and_then(|id| s.directs.iter().find(|d| d.id == id))
            .is_some_and(|d| {
                d.root_command_id.is_none()
                    && d.current_command_id.is_some()
                    && !d.preparation_failed
            })
        {
            return true;
        }
        let current = execution.map(|c| c.id).or_else(|| {
            unified
                .then(|| {
                    tab.intent
                        .and_then(|id| self.ticket_for_view(s, id))
                        .and_then(|t| t.execution_command)
                })
                .flatten()
        });
        let context_root = execution
            .or_else(|| current.and_then(|id| s.commands.iter().find(|c| c.id == id)))
            .map_or(tab.root, RunnerCommand::session_root);
        if s.session_closures
            .iter()
            .any(|closure| closure.root_command_id == context_root)
        {
            return false;
        }
        let Some(command) = execution.or_else(|| {
            s.deferred_manual_turns
                .iter()
                .rev()
                .chain(s.commands.iter().rev())
                .find(|c| {
                    if let Some(current) = current {
                        c.id == current
                    } else {
                        c.kind == CommandKind::RunAgent
                            && c.session_root() == tab.root
                            && selected.is_none_or(|id| c.id == id)
                    }
                })
        }) else {
            return selected.is_none()
                && tab
                    .direct_id
                    .and_then(|id| s.directs.iter().find(|d| d.id == id))
                    .is_some_and(|direct| {
                        self.direct_current_activity(s, direct, Some(index)).working
                    });
        };
        if s.runtime_terminations
            .iter()
            .any(|t| t.command_id == command.id && t.state == TerminationState::Stopped)
        {
            return false;
        }
        if selected.is_none() {
            if let Some(direct) = tab
                .direct_id
                .and_then(|id| s.directs.iter().find(|d| d.id == id))
            {
                return answer_pending
                    || self.direct_current_activity(s, direct, Some(index)).working;
            }
        }
        match command.state {
            CommandState::Pending => return true,
            CommandState::Accepted => {}
            _ => return false,
        }
        let phase = command.agent_progress.as_ref().map(|p| p.phase);
        match phase {
            Some(AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted) => {
                return false
            }
            Some(AgentPhase::Finalizing) => return true,
            // Until the first question record arrives, WaitingInput is all we know.
            Some(AgentPhase::WaitingInput) => return answer_pending,
            _ => {}
        }
        if answer_pending {
            return true;
        }
        !self.session_turn_has_ended(index, command, selected.is_none())
    }

    pub(crate) fn session_turn_has_ended(
        &self,
        index: usize,
        command: &RunnerCommand,
        current: bool,
    ) -> bool {
        let tab = &self.tabs[index];
        if tab
            .statuses
            .get(&command.id)
            .is_some_and(|status| status.final_scan_complete)
        {
            return true;
        }
        // A native follow-up may be accepted while the same command still shows
        // the previous turn's terminal archive event.
        let queued_followup = current
            && self
                .queued_session_prompts
                .range((command.session_root(), 0)..=(command.session_root(), u64::MAX))
                .any(|(_, (_, execution, prompt))| {
                    *execution == Some(command.id)
                        && prompt
                            .native_message_id
                            .as_ref()
                            .is_some_and(|id| !tab.message_positions.contains_key(id))
                });
        !queued_followup
            && tab.archives.get(&command.id).is_some_and(|entries| {
                conversation::current_turn_ended(entries, Some(&tab.message_positions))
            })
    }
}
