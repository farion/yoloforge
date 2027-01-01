use super::*;

pub(crate) fn agent_running(s: &Snapshot, command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent
        && command.state == CommandState::Accepted
        && [
            crate::tr!("Wird gestartet"),
            crate::tr!("In Bearbeitung"),
            crate::tr!("Wird fortgesetzt"),
            crate::tr!("Wird abgeschlossen"),
        ]
        .contains(&session_status(s, command))
}

pub(super) fn completed_card<'a>(s: &'a Snapshot, ticket: &'a Ticket) -> Card<'a> {
    Card {
        ticket,
        command: task_command(s, ticket),
        offline: crate::runner_status::Offline::intent(s, ticket),
        stage: Stage::Result,
        waiting: false,
        failure: None,
        active: false,
        working: false,
        success: true,
        runner_wait: None,
        explanation: intent_status_description(s, ticket),
    }
}

pub(super) fn card<'a>(s: &'a Snapshot, ticket: &'a Ticket) -> Card<'a> {
    let stage = match ticket.status.overview() {
        IntentOverviewColumn::Orchestrator | IntentOverviewColumn::Hidden => Stage::Routing,
        IntentOverviewColumn::Implementer => Stage::Execution,
        IntentOverviewColumn::Validation => Stage::Validation,
        IntentOverviewColumn::Completed => return completed_card(s, ticket),
    };
    let command = current_intent_run(s, ticket);
    let runner_wait = crate::model::intent_runner_wait_description(s, ticket);
    let waiting = ticket.status.requires_attention()
        && (ticket.status.permits("answer") || ticket.status.permits("implement"));
    let failure = (!waiting
        && ticket.status.requires_attention()
        && matches!(ticket.status.tone(), "warning" | "error"))
    .then(|| task_display_status(s, ticket));
    let command_active = runner_wait.is_none()
        && ticket.status.pill_status() == "working"
        && !waiting
        && failure.is_none()
        && command.is_some_and(|c| c.state == CommandState::Accepted);
    let running = command_active && command.is_some_and(|c| agent_running(s, c));
    let analyzing = intent_analyzing(ticket) && ticket.status.pill_status() == "working";
    let offline = crate::runner_status::Offline::intent_with_run(s, ticket, command);
    Card {
        ticket,
        command,
        offline,
        stage,
        waiting,
        failure,
        active: command_active || (analyzing && runner_wait.is_none()),
        working: (running || analyzing) && runner_wait.is_none(),
        success: false,
        explanation: intent_status_description(s, ticket),
        runner_wait,
    }
}

impl Card<'_> {
    pub(super) fn has_continuous_animation(&self) -> bool {
        self.active
            || self.waiting
            || self.runner_wait.is_none() && self.ticket.status.pill_status() == "working"
    }

    pub(super) fn attention(&self) -> FactoryAttention {
        self.attention_at(now_ms())
    }

    pub(super) fn attention_at(&self, now: u64) -> FactoryAttention {
        if self.runner_wait.is_some() {
            return if TicketState::WaitingRunner
                .presentation_status(self.ticket.state_changed_unix_ms, now)
                == "waiting"
            {
                FactoryAttention::WaitingNormal
            } else {
                FactoryAttention::Waiting
            };
        }
        match self.ticket.status.pill_status() {
            "error" => FactoryAttention::Blocked,
            "user" if self.ticket.status.permits("accept") => FactoryAttention::WaitingAcceptance,
            "user" => FactoryAttention::Questions,
            "working" => FactoryAttention::Working,
            "ready" => FactoryAttention::Completed,
            _ if self
                .ticket
                .status
                .presentation_status(self.ticket.state_changed_unix_ms, now)
                == "waiting" =>
            {
                FactoryAttention::WaitingNormal
            }
            _ => FactoryAttention::Waiting,
        }
    }

    pub(super) fn merge_activity(&self) -> Option<&'static str> {
        if self.runner_wait.is_some() || self.ticket.status.is_candidate_phase() {
            return None;
        }
        let command = self.command?;
        if command.state != CommandState::Accepted {
            return None;
        }
        if direct_merge_source(command).is_some() || is_approved_publication(command) {
            Some(crate::tr!("Git prüft die Übernahme"))
        } else if reviewed_merger(command) {
            let progress = command.agent_progress.as_ref()?;
            match progress.phase {
                AgentPhase::Running => Some(crate::tr!("Merger bearbeitet einen Konflikt")),
                AgentPhase::Finalizing if progress.summary == MERGER_GIT_RECHECK => {
                    Some(crate::tr!("Git prüft die Lösung erneut"))
                }
                _ => None,
            }
        } else {
            None
        }
    }

    pub(super) fn starting_execution(&self) -> bool {
        self.active
            && self.stage == Stage::Execution
            && self
                .command
                .and_then(|c| c.agent_progress.as_ref())
                .is_some_and(|p| p.phase == AgentPhase::Starting)
    }

    pub(super) fn status_gear_angle(&self, animate: bool, clock: u64) -> Option<f32> {
        (self.runner_wait.is_none() && self.ticket.status.pill_status() == "working").then(|| {
            if animate {
                (clock % 2400) as f32 / 2400.0 * std::f32::consts::TAU
            } else {
                0.0
            }
        })
    }

    pub(super) fn color(&self, s: &Snapshot) -> Color32 {
        crate::views::intent_display_color(s, self.ticket)
    }

    pub(super) fn status(&self, s: &Snapshot) -> Cow<'static, str> {
        intent_status_label(s, self.ticket)
    }
}

pub(crate) fn intent_status_label(s: &Snapshot, ticket: &Ticket) -> Cow<'static, str> {
    if ticket
        .routing_note
        .starts_with("Wartet auf Integration von ")
        && ticket.status == TicketState::WaitingSource
    {
        return Cow::Owned(ticket.routing_note.clone());
    }
    task_display_status(s, ticket).into()
}

pub(crate) fn intent_card_appearance<'a>(
    s: &'a Snapshot,
    ticket: &'a Ticket,
) -> (Color32, Color32, bool, crate::runner_status::Offline<'a>) {
    let c = card(s, ticket);
    (
        c.color(s),
        card_border_color(s, &c, false, 0),
        c.working,
        c.offline,
    )
}

pub(crate) fn intent_milestones(
    ticket: &Ticket,
    offline: crate::runner_status::Offline,
) -> design::IntentMilestones {
    design::IntentMilestones::new(ticket.status, false).with_runner(offline)
}

impl Lane<'_> {
    pub(super) fn shown_count(&self, state: &FlowState) -> usize {
        if state.expanded.contains(&self.key) {
            self.cards.len()
        } else {
            self.cards.len().min(design::FLOW_VISIBLE_CARDS)
        }
    }
}

pub(super) fn header_fill(active: bool, animate: bool, clock: u64) -> Color32 {
    if !active {
        return design::FLOW_HEADER_FILL;
    }
    let pulse = if animate {
        let phase = (clock % 2100) as f32 / 2100.0 * std::f32::consts::TAU;
        (1.0 - phase.cos()) * 0.5
    } else {
        0.5
    };
    design::FLOW_HEADER_BUSY_LOW.lerp_to_gamma(design::FLOW_HEADER_BUSY_HIGH, pulse)
}

pub(super) fn orchestration_active(s: &Snapshot, project: Option<ProjectId>) -> bool {
    s.commands.iter().any(|c| {
        c.state == CommandState::Accepted
            && project.is_none_or(|p| command_project(s, c) == Some(p))
            && match c.kind {
                CommandKind::RunAgent => c
                    .agent_spec
                    .as_ref()
                    .is_some_and(|a| a.role == "orchestrator"),
                CommandKind::PrepareWorkspace => s.streams.iter().any(|w| {
                    w.id == c.stream_id && w.goal == "Orchestrator" && w.ticket_ids.is_empty()
                }),
                _ => false,
            }
            && c.agent_progress
                .as_ref()
                .is_none_or(|p| matches!(p.phase, AgentPhase::Starting | AgentPhase::Running))
            && !s
                .questions
                .iter()
                .any(|q| q.command_id == c.id && needs_answer(q))
            && !s
                .tickets
                .iter()
                .any(|t| task_command(s, t).is_some_and(|tc| tc.id == c.id))
    })
}

pub(super) fn flow_cards<'a>(
    s: &'a Snapshot,
    project: Option<ProjectId>,
) -> impl Iterator<Item = Card<'a>> + use<'a> {
    s.tickets.iter().filter_map(move |ticket| {
        if ticket.status.visible_overview_column().is_none()
            || project.is_some_and(|p| p != ticket.project_id)
            || s.projects
                .iter()
                .any(|p| p.id == ticket.project_id && p.deleted)
        {
            return None;
        }
        Some(card(s, ticket))
    })
}

pub(super) fn lanes<'a>(
    s: &'a Snapshot,
    state: &FlowState,
    project: Option<ProjectId>,
) -> [Lane<'a>; 4] {
    let mut result = [
        Lane {
            key: "routing".into(),
            icon: icons::ROBOT,
            title: "Orchestrator".into(),
            stage: Stage::Routing,
            cards: vec![],
        },
        Lane {
            key: "implementation".into(),
            icon: icons::ROBOT,
            title: "Implementer".into(),
            stage: Stage::Execution,
            cards: vec![],
        },
        Lane {
            key: "validation".into(),
            icon: icons::SHIELD_CHECK,
            title: crate::tr!("Validierung").into(),
            stage: Stage::Validation,
            cards: vec![],
        },
        Lane {
            key: "completed".into(),
            icon: icons::CHECK_CIRCLE,
            title: crate::tr!("Warten auf Abnahme").into(),
            stage: Stage::Result,
            cards: vec![],
        },
    ];
    for card in flow_cards(s, project) {
        if state.hidden.contains(&card.ticket.id) {
            continue;
        }
        result[card.stage as usize].cards.push(card);
    }
    for lane in &mut result {
        if lane.stage == Stage::Result {
            // Show the newest results first with a stable order for equal timestamps.
            lane.cards
                .sort_by_key(|c| std::cmp::Reverse((c.ticket.created_unix_ms, c.ticket.id)));
            continue;
        }
        lane.cards.sort_by_key(|c| {
            (
                !(c.working || c.waiting),
                if c.waiting {
                    0
                } else if c.failure.is_some() {
                    1
                } else if c.active {
                    2
                } else {
                    3
                },
                std::cmp::Reverse(c.ticket.priority),
                c.ticket.created_unix_ms,
                c.ticket.id,
            )
        });
        if lane.stage == Stage::Routing {
            let order = s
                .scheduler_policies
                .iter()
                .find(|policy| Some(policy.project_id) == project)
                .map_or(&[][..], |policy| policy.intent_order.as_slice());
            let slots: Vec<_> = lane
                .cards
                .iter()
                .enumerate()
                .filter(|(_, c)| ordering::movable(s, c.ticket))
                .map(|(index, _)| index)
                .collect();
            let mut waiting: Vec<_> = slots
                .iter()
                .map(|index| lane.cards[*index].ticket.id)
                .collect();
            waiting.sort_by_key(|id| factory_core::intent_order::position(order, *id));
            let positions: BTreeMap<_, _> = waiting.into_iter().zip(slots).collect();
            let original: BTreeMap<_, _> = lane
                .cards
                .iter()
                .enumerate()
                .map(|(index, card)| (card.ticket.id, index))
                .collect();
            lane.cards.sort_by_key(|card| {
                positions
                    .get(&card.ticket.id)
                    .copied()
                    .unwrap_or(original[&card.ticket.id])
            });
        }
    }
    result
}
