use super::*;

impl App {
    pub(crate) fn integration_tab_status(&self, ticket: &Ticket) -> Option<design::RunTabStatus> {
        use design::RunTabStatus::*;
        use egui_phosphor::regular::{CHECK, WARNING};
        use factory_protocol::project_sync::IntegrationStatus;
        // The Intent owns the current workflow state. A separately polled
        // integration receipt must not keep an accepted/queued Intent running.
        use factory_core::TicketState::*;
        if matches!(
            ticket.status,
            IntegrationQueued
                | IntegrationCheckQueued
                | IntegrationCheckPreparing
                | IntegrationCheckRunning
                | IntegrationRepairQueued
                | IntegrationRepairRunning
                | IntegrationModelProblem
                | IntegrationFailure
                | IntegrationBug
                | IntegrationReconnecting
                | IntegrationRetry
                | IntegrationAgentMerge
                | IntegrationCheckoutBlocked
                | IntegrationCheckoutResume
                | TargetMainPending
                | TargetMainConfirmed
                | WaitingAcceptance
                | Accepted
                | Done
                | MergerExhausted
                | LegacyFactoryConfirmed
                | Cancelled
        ) {
            let color = intent_wait_color(ticket.status, ticket.state_changed_unix_ms);
            return Some(if ticket.status.pill_status() == "working" {
                if self.online {
                    Working(BLUE)
                } else {
                    Idle
                }
            } else {
                let label = crate::model::intent_status_label(ticket.status);
                Glyph(design::labeled_status_icon(label, color), color, label)
            });
        }
        let progress = &self.intent_integrations.get(&ticket.id)?.progress;
        Some(if progress.status == IntegrationStatus::Integrated {
            Glyph(CHECK, GREEN, crate::tr!("Abgeschlossen"))
        } else if self.online && progress.working {
            Working(BLUE)
        } else if progress.blocker.is_some() {
            Glyph(WARNING, RED, crate::tr!("Übernahme blockiert"))
        } else {
            // A finished repair is only a candidate, not an integrated result.
            design::RunTabStatus::waiting(crate::tr!("Wartet auf Übernahme"))
        })
    }

    pub(super) fn run_tab_status(
        &self,
        snapshot: &Snapshot,
        ticket: &Ticket,
        run: &RunnerCommand,
        attempts: &[&RunnerCommand],
    ) -> design::RunTabStatus {
        use crate::app::PURPLE;
        use design::RunTabStatus::*;
        use egui_phosphor::regular::{CHECK, PAUSE, QUESTION, WARNING, X};
        let stage = intent_run_stage(run);
        let current_phase = match ticket.status.overview() {
            factory_core::IntentOverviewColumn::Orchestrator => stage == "Orchestrator",
            factory_core::IntentOverviewColumn::Implementer => {
                matches!(stage, "Implementer" | "Discussion")
            }
            factory_core::IntentOverviewColumn::Validation => {
                if ticket.status.completed_milestones() == 3 {
                    matches!(stage, "Integrator" | "Git Merge")
                } else {
                    stage == "Reviewer"
                }
            }
            _ => false,
        };
        if current_phase && ticket.status.pill_status() == "technical" {
            return Glyph(
                egui_phosphor::regular::CLOCK,
                intent_wait_color(ticket.status, ticket.state_changed_unix_ms),
                crate::model::intent_status_label(ticket.status),
            );
        }
        let status = session_status(snapshot, run);
        if stage == "Implementer" && status == crate::tr!("Braucht Antwort") {
            return Glyph(QUESTION, PURPLE, status);
        }
        if self.online
            && stage == "Implementer"
            && run.state == CommandState::Accepted
            && !runner_offline_for_command(snapshot, run)
            && ![crate::tr!("Pausiert"), crate::tr!("OpenCode-Turn pausiert")].contains(&status)
        {
            if let Some(state) = snapshot.session_states.get(&run.id) {
                use factory_protocol::interactive::InteractiveState as I;
                return match state {
                    I::NeedsInput => Glyph(QUESTION, PURPLE, crate::tr!("Braucht Antwort")),
                    I::Delivering => {
                        design::RunTabStatus::waiting(crate::tr!("Wartet auf Zustellung"))
                    }
                    I::WaitingTurn => design::RunTabStatus::waiting(crate::tr!("In Warteschlange")),
                    I::Retry(_) => {
                        design::RunTabStatus::waiting(crate::tr!("Wartet auf Runner-Rückmeldung"))
                    }
                    I::Failed => Glyph(WARNING, RED, crate::tr!("Fehlgeschlagen")),
                    I::Idle => Idle,
                    I::Paused => Glyph(PAUSE, AMBER, crate::tr!("Projekt pausiert")),
                    _ => Working(BLUE),
                };
            }
        }
        if matches!(stage, "Integrator" | "Git Merge") {
            if let Some(status) = self.integration_tab_status(ticket) {
                return status;
            }
        }
        // A live attempt still belongs to this phase while an older attempt is being read.
        if self.online
            && attempts.iter().any(|c| {
                let matching_tabs = || {
                    self.tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, tab)| tab.intent == Some(ticket.id))
                };
                !runner_offline_for_command(snapshot, c)
                    && (matching_tabs()
                        .any(|(index, _)| self.tab_prompt_pending_for(index, c.session_root()))
                        || crate::overview::agent_running(snapshot, c)
                            && c.agent_progress.as_ref().is_none_or(|p| {
                                matches!(
                                    p.phase,
                                    AgentPhase::Starting
                                        | AgentPhase::Running
                                        | AgentPhase::Finalizing
                                )
                            })
                            && (c
                                .agent_progress
                                .as_ref()
                                .is_some_and(|p| p.phase == AgentPhase::Finalizing)
                                || !matching_tabs()
                                    .any(|(index, _)| self.session_turn_has_ended(index, c, true))))
            })
        {
            return Working(BLUE);
        }
        if stage != "Discussion" {
            if stage == "Reviewer" {
                use factory_protocol::desktop_reads::ReviewOutcome::*;
                return match self
                    .intent_review_outcomes
                    .get(&ticket.id)
                    .and_then(|outcomes| outcomes.get(&run.id))
                {
                    Some(Approved) => Glyph(CHECK, GREEN, crate::tr!("Freigegeben")),
                    Some(NotApproved) => Glyph(X, RED, crate::tr!("Nicht freigegeben")),
                    None if run.state == CommandState::Failed => {
                        Glyph(X, RED, crate::tr!("Fehlgeschlagen"))
                    }
                    None if run.state == CommandState::Succeeded => {
                        design::RunTabStatus::waiting(crate::tr!("Wartet auf Review-Entscheidung"))
                    }
                    _ => Idle,
                };
            }
            if command_publication_blocked(run) && !review_snapshot_retry_pending(run) {
                return Glyph(WARNING, RED, crate::tr!("Übernahme blockiert"));
            }
            match run.state {
                CommandState::Succeeded => return Glyph(CHECK, GREEN, crate::tr!("Abgeschlossen")),
                CommandState::Failed => return Glyph(X, RED, crate::tr!("Fehlgeschlagen")),
                _ => {}
            }
            if stage == "Implementer" {
                if [
                    crate::tr!("Pausiert"),
                    crate::tr!("OpenCode-Turn pausiert"),
                    crate::tr!("Unterbrochen"),
                ]
                .contains(&status)
                {
                    return Glyph(PAUSE, AMBER, status);
                }
                if runner_offline_for_command(snapshot, run) {
                    return design::RunTabStatus::waiting(crate::tr!(
                        "Wartet auf Runner-Rückmeldung"
                    ));
                }
                if run.state == CommandState::Pending {
                    return design::RunTabStatus::waiting(status);
                }
            } else {
                return Idle;
            }
        }
        if !self.online {
            return Idle;
        }
        let root = run.session_root();
        let prompt_blocked = snapshot.questions.iter().any(|q| {
            question_blocks_prompt(q)
                && snapshot
                    .commands
                    .iter()
                    .any(|c| c.id == q.command_id && c.session_root() == root)
        });
        let prompt = self.session_prompt_state(ticket.project_id, root, prompt_blocked);
        if prompt.show_composer && prompt.send_blocked.is_none() {
            Promptable
        } else {
            Idle
        }
    }
}
