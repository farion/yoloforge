//! Live task flow. Motion follows observed states, never simulated progress.
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, PURPLE, RED},
    design,
    model::{
        command_project, current_intent_run, intent_analyzing, intent_run_role, intent_status_description, needs_answer,
        session_status, task_command, task_display_status, task_intent_source, task_intent_text, Page,
    },
};
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use crate::conversation::PreviewLine;
#[cfg(test)]
use egui::text::LayoutJob;
use egui_phosphor::regular as icons;
use factory_core::*;
use factory_protocol::models::ModelAccess;
use factory_protocol::Snapshot;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// In ascending priority: work never masks a question or a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FactoryAttention {
    Completed,
    WaitingAcceptance,
    WaitingNormal,
    Waiting,
    Working,
    Questions,
    Blocked,
}

impl FactoryAttention {
    pub(crate) fn rail_indicator(self) -> design::RowIndicator {
        match self {
            Self::Waiting | Self::WaitingNormal => design::RowIndicator::Status(
                icons::CLOCK, if self == Self::Waiting { AMBER } else { BLUE }, crate::tr!("Wartende Intents")),
            _ => self.indicator(),
        }
    }

    pub(crate) fn from_indexed(attention: factory_protocol::desktop_reads::OverviewAttention, acceptance: bool, yellow_at: Option<u64>, now: u64) -> Self {
        use factory_protocol::desktop_reads::OverviewAttention as A;
        match attention {
            A::Completed => Self::Completed,
            A::Waiting if yellow_at.is_some_and(|at| now >= at) => Self::Waiting,
            A::Waiting => Self::WaitingNormal,
            A::Working => Self::Working,
            A::Questions if acceptance => Self::WaitingAcceptance,
            A::Questions => Self::Questions,
            A::Blocked => Self::Blocked,
        }
    }

    pub(crate) fn indicator(self) -> design::RowIndicator {
        let (icon, color, hint) = match self {
            Self::Working => return design::RowIndicator::Activity(BLUE, crate::tr!("Factory arbeitet")),
            Self::Waiting => (icons::CLOCK, AMBER, crate::tr!("Wartende Intents")),
            Self::WaitingNormal => (icons::CLOCK, BLUE, crate::tr!("Wartende Intents")),
            Self::Blocked => (icons::WARNING_CIRCLE, RED, crate::tr!("Blockierte oder fehlgeschlagene Intents")),
            Self::Questions => (icons::QUESTION, PURPLE, crate::tr!("Antwort oder Entscheidung erforderlich")),
            Self::WaitingAcceptance => (design::ACCEPTANCE_ICON, PURPLE, crate::tr!("Warten auf Abnahme")),
            Self::Completed => (icons::CHECK_CIRCLE, GREEN, crate::tr!("Nur erledigte Intents")),
        };
        design::RowIndicator::Status(icon, color, hint)
    }
}

pub(crate) fn navigation(ui: &mut egui::Ui, selected: bool, attention: Option<FactoryAttention>, motion: bool) -> egui::Response {
    let page = Page::Overview;
    match attention.map(FactoryAttention::indicator) {
        Some(design::RowIndicator::Activity(color, hint)) => design::navigation_row_with_activity(
            ui, page.icon(), page.title(), selected, motion, color, hint),
        Some(design::RowIndicator::Status(icon, color, hint)) => design::navigation_row_with_status_icon(
            ui, page.icon(), page.title(), selected, icon, color, hint),
        None => design::navigation_row_with_icon(ui, Some(page.icon()), page.title(), selected, None),
    }
}

pub(crate) fn factory_attention(
    s: &Snapshot,
    state: &FlowState,
    selected_project: Option<ProjectId>,
) -> Option<FactoryAttention> {
    lanes(s, state, Some(selected_project?))
        .iter()
        .flat_map(|lane| lane.cards.iter().take(lane.shown_count(state)))
        .map(|card| card.attention())
        .max()
}

impl App {
    pub(crate) fn project_overview_attention(&self, snapshot: Option<&Snapshot>, project: ProjectId) -> Option<FactoryAttention> {
        if !self.online { return None; }
        let snapshot = snapshot?;
        if let Some(entry) = self.project_picker.get(&project) {
            return entry.overview_attention.map(|state|
                FactoryAttention::from_indexed(state, entry.overview_waiting_acceptance, entry.overview_wait_yellow_at_ms, now_ms()));
        }
        if crate::model::server_supports(snapshot, factory_protocol::desktop_reads::CAPABILITY) {
            let counts = self.navigation_counts.as_ref().filter(|counts| counts.project_id == project)?;
            return counts.overview_attention.map(|state|
                FactoryAttention::from_indexed(state, counts.overview_waiting_acceptance, counts.overview_wait_yellow_at_ms, now_ms()));
        }
        factory_attention(snapshot, &self.factory_flow, Some(project))
    }
}

pub struct FlowState {
    // Let render tests compare animated and static output without a UI setting.
    #[cfg(test)]
    pub motion: bool,
    expanded: BTreeSet<String>,
    source: Option<(String, BootId)>,
    positions: BTreeMap<TicketId, Motion>,
    stages: BTreeMap<TicketId, Stage>,
    layout: Option<(Option<ProjectId>, u32)>,
    clock: u64,
    dismissal_clock: u64,
    last_wall: Option<u64>,
    was_online: bool,
    activity: BTreeMap<CommandId, ActivityPreview>,
    visible: BTreeMap<TicketId, DepartingCard>,
    departures: BTreeMap<TicketId, DepartingCard>,
    hidden: BTreeSet<TicketId>,
    accept_requests: BTreeMap<u64, TicketId>,
    close_errors: BTreeMap<TicketId, String>,
    returning: BTreeMap<TicketId, (u64, f32)>,
    accepted: BTreeSet<TicketId>,
    dismissal_lanes: [bool; 4],
}

#[derive(Clone)]
struct DepartingCard {
    ticket: Ticket,
    position: Vec2,
    size: Vec2,
    since: u64,
    activity: Option<(String, Vec<PreviewLine>)>,
}

#[derive(Default)]
struct ActivityPreview {
    request: Option<u64>,
    next_poll: Option<Instant>,
    complete: bool,
    revisions: Vec<(CommandId, u64)>,
    lines: Vec<PreviewLine>,
}

impl Default for FlowState {
    fn default() -> Self {
        Self {
            #[cfg(test)]
            motion: true,
            expanded: BTreeSet::new(),
            source: None,
            positions: BTreeMap::new(),
            stages: BTreeMap::new(),
            layout: None,
            clock: 0,
            dismissal_clock: 0,
            last_wall: None,
            was_online: false,
            activity: BTreeMap::new(),
            visible: BTreeMap::new(),
            departures: BTreeMap::new(),
            hidden: BTreeSet::new(),
            accept_requests: BTreeMap::new(),
            close_errors: BTreeMap::new(),
            returning: BTreeMap::new(),
            accepted: BTreeSet::new(),
            dismissal_lanes: [false; 4],
        }
    }
}

#[derive(Clone)]
struct Motion {
    stage: Stage,
    from: Vec2,
    to: Vec2,
    since: u64,
    realtime: bool,
}
impl Motion {
    fn at(&self, clock: u64) -> Vec2 {
        let t =
            (clock.saturating_sub(self.since) as f32 / design::FLOW_TRANSITION_MS).clamp(0.0, 1.0);
        if t == 1.0 { return self.to; }
        self.from + (self.to - self.from) * (t * t * (3.0 - 2.0 * t))
    }
}

impl FlowState {
    pub(crate) fn animations_enabled(&self) -> bool {
        #[cfg(test)]
        { self.motion }
        #[cfg(not(test))]
        { true }
    }

    pub fn cancel_activity_requests(&mut self) {
        for preview in self.activity.values_mut() {
            preview.request = None;
        }
    }

    pub fn clear_activity(&mut self) {
        self.activity.clear();
    }

    fn activity_lines(&self, execution: Option<CommandId>) -> Option<&[PreviewLine]> {
        self.activity.get(&execution?).map(|preview| preview.lines.as_slice()).filter(|lines| !lines.is_empty())
    }

    /// Called on every shell frame, not just while Overview is selected.
    pub fn observe(&mut self, server: &str, s: &Snapshot, online: bool, wall: u64) {
        let source = (server.to_owned(), s.boot_id);
        if self.source.as_ref() != Some(&source) {
            *self = Self {
                #[cfg(test)]
                motion: self.motion,
                source: Some(source),
                ..Self::default()
            };
        }
        if online && self.was_online {
            self.clock += wall.saturating_sub(self.last_wall.unwrap_or(wall));
        }
        // Closing and restoring user actions must finish even when the connection drops.
        self.dismissal_clock += wall.saturating_sub(self.last_wall.unwrap_or(wall));
        self.last_wall = Some(wall);
        self.was_online = online;
    }

    fn moving(&self) -> bool {
        self.positions.values().any(|position| {
            let clock = if position.realtime { self.dismissal_clock } else { self.clock };
            position.at(clock) != position.to
        })
    }

    pub(crate) fn reset_card_positions(&mut self) {
        self.positions.clear();
        self.stages.clear();
        self.visible.clear();
        self.departures.clear();
        self.returning.clear();
    }

    pub(crate) fn accept_started(&mut self, id: TicketId, request: u64) {
        self.hidden.insert(id);
        self.close_errors.remove(&id);
        self.accept_requests.insert(request, id);
    }

    pub(crate) fn accept_result(&mut self, request: u64, error: Option<&str>, retrying: bool) {
        let Some(&id) = self.accept_requests.get(&request) else { return };
        if let Some(error) = error {
            let was_hidden = self.hidden.remove(&id);
            self.close_errors.insert(id, error.to_owned());
            if was_hidden {
                let progress = self.departures.remove(&id)
                    .map(|card| self.progress(card.since)).unwrap_or(1.0);
                self.returning.insert(id, (self.dismissal_clock, progress));
            }
        } else {
            self.hidden.insert(id);
            self.close_errors.remove(&id);
            self.accepted.insert(id);
        }
        if !retrying { self.accept_requests.remove(&request); }
    }

    fn progress(&self, since: u64) -> f32 {
        if !self.animations_enabled() { return 1.0; }
        let t = (self.dismissal_clock.saturating_sub(since) as f32 / design::FLOW_TRANSITION_MS).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn reconcile_cards(&mut self, present: &BTreeSet<TicketId>) {
        for (&id, card) in &self.visible {
            if !present.contains(&id) {
                self.departures.entry(id).or_insert_with(|| DepartingCard {
                    since: self.dismissal_clock, ..card.clone()
                });
            }
        }
        self.visible.retain(|id, _| present.contains(id));
        let clock = self.dismissal_clock;
        self.departures.retain(|id, card| !present.contains(id)
            && clock.saturating_sub(card.since) < design::FLOW_TRANSITION_MS as u64);
        self.returning.retain(|_, (since, _)| clock.saturating_sub(*since) < design::FLOW_TRANSITION_MS as u64);
    }

    fn changed_lanes(&mut self, lanes: &[Lane<'_>]) -> [bool; 4] {
        let stages: BTreeMap<_, _> = lanes.iter().flat_map(|lane| {
            lane.cards.iter().map(|card| (card.ticket.id, lane.stage))
        }).collect();
        let mut changed = [false; 4];
        self.dismissal_lanes = [false; 4];
        for (&id, &stage) in &stages {
            if let Some(&previous) = self.stages.get(&id).filter(|&&previous| previous != stage) {
                changed[previous as usize] = true;
                changed[stage as usize] = true;
            }
        }
        for (&id, &stage) in &self.stages {
            if !stages.contains_key(&id) {
                changed[stage as usize] = true;
                self.dismissal_lanes[stage as usize] = true;
            }
        }
        for (&id, &stage) in &stages {
            if self.returning.contains_key(&id) {
                changed[stage as usize] = true;
                self.dismissal_lanes[stage as usize] = true;
            }
        }
        self.stages = stages;
        changed
    }

    fn position(&mut self, id: TicketId, stage: Stage, target: Vec2, reflow: bool) -> Vec2 {
        let animate = self.animations_enabled();
        let entry = self.positions.entry(id).or_insert(Motion {
            stage,
            from: target,
            to: target,
            since: self.clock,
            realtime: false,
        });
        if !animate || entry.stage != stage || (reflow && entry.to != target) {
            let from = if animate { entry.at(if entry.realtime { self.dismissal_clock } else { self.clock }) } else { target };
            let realtime = self.dismissal_lanes[stage as usize];
            *entry = Motion { stage, from, to: target,
                since: if realtime { self.dismissal_clock } else { self.clock }, realtime };
        } else if entry.to != target {
            // Unrelated changes (such as an inline preview resizing) aren't
            // phase transitions. Preserve any motion already in progress.
            entry.from = target + (entry.from - entry.to);
            entry.to = target;
        }
        entry.at(if entry.realtime { self.dismissal_clock } else { self.clock })
    }
}

pub(crate) fn receive_activity(
    app: &mut App,
    execution: CommandId,
    request: u64,
    result: Result<Vec<(CommandId, factory_protocol::ArchiveWindow)>, String>,
) {
    let Some(preview) = app.factory_flow.activity.get_mut(&execution).filter(|p| p.request == Some(request)) else { return; };
    preview.request = None;
    let Ok(windows) = result else { return; };
    preview.complete = windows.iter().all(|(_, window)|
        window.status.as_ref().is_some_and(|s| s.final_scan_complete));
    let revisions: Vec<_> = windows.iter().map(|(id, window)| (*id, window.latest_sequence)).collect();
    if preview.revisions == revisions { return; }
    preview.revisions = revisions;
    let root = app.snapshot.as_ref().and_then(|s| s.commands.iter().find(|c| c.id == execution))
        .map_or(execution, RunnerCommand::session_root);
    let mut positions = BTreeMap::new();
    let mut observed = BTreeMap::new();
    for (_, window) in &windows {
        for entry in &window.entries {
            if let Some(id) = entry.message["id"].as_str() {
                let position = window.positions.get(&entry.sequence).copied().unwrap_or(entry.sequence);
                if observed.get(id).is_none_or(|seen|*seen<=window.latest_sequence) {
                    positions.insert(id.to_owned(),position);
                    observed.insert(id.to_owned(),window.latest_sequence);
                }
            }
        }
    }
    let entries = crate::conversation::ordered_messages(windows.into_iter().flat_map(|(id, window)|
        window.entries.into_iter().map(move |entry| (id, std::sync::Arc::new(entry)))), false, Some(&positions));
    let lines = crate::conversation::preview_lines(app, root, entries, TOOLTIP_ACTIVITY_ROWS);
    app.factory_flow.activity.get_mut(&execution).unwrap().lines = lines;
}

fn activity_sources(s: &Snapshot, run: &RunnerCommand) -> Vec<CommandId> {
    let mut sources = Vec::new();
    let mut next = Some(run.id);
    for _ in 0..3 {
        let Some(id) = next.filter(|id| !sources.contains(id)) else { break; };
        sources.push(id);
        next = s.commands.iter().find(|c| c.id == id).and_then(|c|
            c.agent_spec.as_ref()?.continuation.as_ref().map(|link| link.previous_command_id));
    }
    sources
}

fn poll_activity(ui: &egui::Ui, app: &mut App, s: &Snapshot, runs: BTreeSet<CommandId>) {
    if !app.online || runs.is_empty() { return; }
    let now = Instant::now();
    let mut slots = 4usize.saturating_sub(app.factory_flow.activity.values().filter(|p| p.request.is_some()).count());
    let mut commands: Vec<_> = s.commands.iter().filter(|c| runs.contains(&c.id)).collect();
    commands.sort_by_key(|c| app.factory_flow.activity.get(&c.id).and_then(|p| p.next_poll));
    for command in commands {
        let preview = app.factory_flow.activity.entry(command.id).or_default();
        if preview.request.is_some() { continue; }
        if preview.complete { continue; }
        if let Some(next) = preview.next_poll.filter(|next| *next > now) {
            ui.ctx().request_repaint_after(next - now);
            continue;
        }
        if slots == 0 { continue; }
        let request = app.next_request;
        if app.backend.overview_archive(command.id, request, activity_sources(s, command), preview.revisions.clone()) {
            app.next_request += 1;
            slots -= 1;
            preview.request = Some(request);
            preview.next_poll = Some(now + Duration::from_secs(if matches!(command.state, CommandState::Pending | CommandState::Accepted) { 2 } else { 10 }));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Routing,
    Execution,
    Validation,
    Result,
}

fn is_approved_publication(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| spec.role == APPROVED_PUBLICATION_ROLE)
}

struct Card<'a> {
    ticket: &'a Ticket,
    command: Option<&'a RunnerCommand>,
    stage: Stage,
    waiting: bool,
    failure: Option<&'static str>,
    active: bool,
    working: bool,
    success: bool,
    runner_wait: Option<String>,
}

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

fn completed_card<'a>(s: &'a Snapshot, ticket: &'a Ticket) -> Card<'a> {
    Card {
        ticket,
        command: task_command(s, ticket),
        stage: Stage::Result,
        waiting: false,
        failure: None,
        active: false,
        working: false,
        success: true,
        runner_wait: None,
    }
}

fn card<'a>(s: &'a Snapshot, ticket: &'a Ticket) -> Card<'a> {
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
    let failure = (!waiting && ticket.status.requires_attention()
        && matches!(ticket.status.tone(), "warning" | "error"))
        .then(|| task_display_status(s, ticket));
    let command_active = runner_wait.is_none() && ticket.status.pill_status() == "working"
        && !waiting && failure.is_none() && command.is_some_and(|c|
        c.state == CommandState::Accepted);
    let running = command_active && command.is_some_and(|c| agent_running(s, c));
    let analyzing = intent_analyzing(ticket) && ticket.status.pill_status() == "working";
    Card { ticket, command, stage, waiting, failure, active: command_active || (analyzing && runner_wait.is_none()),
        working: (running || analyzing) && runner_wait.is_none(), success: false, runner_wait }
}

impl Card<'_> {
    fn has_continuous_animation(&self) -> bool {
        self.active || self.waiting
            || self.runner_wait.is_none() && self.ticket.status.pill_status() == "working"
    }

    fn attention(&self) -> FactoryAttention {
        self.attention_at(now_ms())
    }

    fn attention_at(&self, now: u64) -> FactoryAttention {
        if self.runner_wait.is_some() {
            return if TicketState::WaitingRunner.presentation_status(self.ticket.state_changed_unix_ms, now) == "waiting" {
                FactoryAttention::WaitingNormal
            } else { FactoryAttention::Waiting };
        }
        match self.ticket.status.pill_status() {
            "error" => FactoryAttention::Blocked,
            "user" if self.ticket.status.permits("accept") => FactoryAttention::WaitingAcceptance,
            "user" => FactoryAttention::Questions,
            "working" => FactoryAttention::Working,
            "ready" => FactoryAttention::Completed,
            _ if self.ticket.status.presentation_status(self.ticket.state_changed_unix_ms, now) == "waiting" =>
                FactoryAttention::WaitingNormal,
            _ => FactoryAttention::Waiting,
        }
    }

    fn merge_activity(&self) -> Option<&'static str> {
        if self.runner_wait.is_some() { return None; }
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
                AgentPhase::Finalizing if progress.summary == MERGER_GIT_RECHECK => Some(crate::tr!("Git prüft die Lösung erneut")),
                _ => None,
            }
        } else {
            None
        }
    }
    fn starting_execution(&self) -> bool {
        self.active
            && self.stage == Stage::Execution
            && self
                .command
                .and_then(|c| c.agent_progress.as_ref())
                .is_some_and(|p| p.phase == AgentPhase::Starting)
    }

    fn status_gear_angle(&self, animate: bool, clock: u64) -> Option<f32> {
        (self.runner_wait.is_none() && self.ticket.status.pill_status() == "working").then(|| {
            if animate {
                (clock % 2400) as f32 / 2400.0 * std::f32::consts::TAU
            } else {
                0.0
            }
        })
    }

    fn color(&self, _s: &Snapshot) -> Color32 {
        crate::views::intent_wait_color(
            if self.runner_wait.is_some() { TicketState::WaitingRunner } else { self.ticket.status },
            self.ticket.state_changed_unix_ms)
    }
    fn status(&self, s: &Snapshot) -> &'static str {
        task_display_status(s, self.ticket)
    }

    fn status_label(&self, s: &Snapshot) -> Cow<'static, str> {
        self.status(s).into()
    }

}

pub(crate) fn intent_status_label(s: &Snapshot, ticket: &Ticket) -> Cow<'static, str> {
    task_display_status(s, ticket).into()
}

pub(crate) fn intent_card_appearance(s: &Snapshot, ticket: &Ticket) -> (Color32, Color32, bool) {
    let c = card(s, ticket);
    (c.color(s), card_border_color(s, &c, false, 0), c.working)
}

pub(crate) fn intent_milestones(_s: &Snapshot, ticket: &Ticket) -> design::IntentMilestones {
    design::IntentMilestones::new(ticket.status, false)
}

struct Lane<'a> {
    key: String,
    icon: &'static str,
    title: String,
    stage: Stage,
    cards: Vec<Card<'a>>,
}

impl Lane<'_> {
    fn shown_count(&self, state: &FlowState) -> usize {
        if state.expanded.contains(&self.key) {
            self.cards.len()
        } else {
            self.cards.len().min(design::FLOW_VISIBLE_CARDS)
        }
    }
}

const HEADER_HEIGHT: f32 = 54.0;
const CANVAS_TOP: f32 = 12.0;
const CANVAS_SIDE_INSET: f32 = 12.0;

fn header_fill(active: bool, animate: bool, clock: u64) -> Color32 {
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

fn orchestration_active(s: &Snapshot, project: Option<ProjectId>) -> bool {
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

fn flow_cards<'a>(
    s: &'a Snapshot,
    project: Option<ProjectId>,
) -> impl Iterator<Item = Card<'a>> + use<'a> {
    s.tickets.iter().filter_map(move |ticket| {
        if ticket.status.visible_overview_column().is_none()
            || project.is_some_and(|p| p != ticket.project_id)
            || s.projects.iter().any(|p| p.id == ticket.project_id && p.deleted)
        {
            return None;
        }
        Some(card(s, ticket))
    })
}

fn lanes<'a>(s: &'a Snapshot, state: &FlowState, project: Option<ProjectId>) -> [Lane<'a>; 4] {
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
        if state.hidden.contains(&card.ticket.id) { continue; }
        result[card.stage as usize].cards.push(card);
    }
    for lane in &mut result {
        if lane.stage == Stage::Result {
            // Show the newest results first with a stable order for equal timestamps.
            lane.cards.sort_by_key(|c| std::cmp::Reverse((c.ticket.created_unix_ms, c.ticket.id)));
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
    }
    result
}

pub(crate) fn show_loading(ui: &mut egui::Ui) {
    crate::skeleton::show(ui, crate::skeleton::Kind::Overview);
}

fn missing_validation(app: &App, project: ProjectId) -> bool {
    app.project_picker.get(&project).and_then(|entry| entry.validation_script) == Some(false)
}

fn validation_notice(ui: &mut egui::Ui) -> bool {
    egui::Frame::new().fill(AMBER.gamma_multiply(0.12)).corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(crate::tr!("Kein Validate-Script vorhanden."))
                    .color(AMBER)).wrap());
                let link = ui.link(crate::tr!("In einem neuen Chat erstellen"));
                #[cfg(test)]
                ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-validation-chat-link"), link.rect));
                link.clicked()
            }).inner
        }).inner
}

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    let Some(project) = app.settings.project else { return };
    let Some(s) = app.snapshot.clone() else {
        show_loading(ui);
        return;
    };
    // A snapshot from metadata or another view is not an empty Overview.
    let overview_loaded = app.desktop_window.as_ref().is_some_and(|(query, ..)|
        query.view == "overview" && query.project == Some(project) && app.backend.desktop_query_is_current(query));
    if !overview_loaded && (app.desktop_window.is_some() || crate::model::server_supports(
        &s, factory_protocol::desktop_reads::SCROLL_CAPABILITY)) {
        app.factory_flow.reset_card_positions();
        show_loading(ui);
        return;
    }
    let show_activity = !app.settings.hide_overview_session_activity;
    let needs_validation = missing_validation(app, project);
    let implementation_capacity = s.project_capacity.get(&project);
    let implementation_limit = s.projects.iter().find(|p| p.id == project && !p.deleted).map(|p|p.max_sessions);
    let project = Some(project);
    let layout = (project, ui.available_width().round() as u32);
    if app.factory_flow.layout != Some(layout) {
        app.factory_flow.reset_card_positions();
        app.factory_flow.layout = Some(layout);
    }
    let confirmed: Vec<_> = app.factory_flow.accepted.iter().copied().filter(|id|
        !s.tickets.iter().any(|ticket| ticket.id == *id && ticket.status.visible_overview_column().is_some())).collect();
    for id in confirmed {
        app.factory_flow.hidden.remove(&id);
        app.factory_flow.accepted.remove(&id);
    }
    let lanes = lanes(&s, &app.factory_flow, project);
    app.factory_flow.reconcile_cards(&lanes.iter().flat_map(|lane| lane.cards.iter().map(|c| c.ticket.id)).collect());
    let changed = app.factory_flow.changed_lanes(&lanes);
    let runs: BTreeMap<_, _> = lanes.iter()
        .flat_map(|lane| lane.cards.iter().take(lane.shown_count(&app.factory_flow)))
        .filter_map(|card| overview_activity_run(&s, card.ticket).map(|run| (card.ticket.id, run)))
        .collect();
    let git_activity: BTreeMap<_, Vec<PreviewLine>> = lanes.iter()
        .flat_map(|lane| lane.cards.iter().take(lane.shown_count(&app.factory_flow)))
        .filter_map(|card| {
            let lines: Vec<PreviewLine> = overview_git_commands(&s, card.ticket).iter()
                .filter(|line| !line.trim().is_empty())
                .map(|line| egui::text::LayoutJob::simple(
                    line.clone(), activity_font(), Color32::LIGHT_GRAY, f32::INFINITY,
                ).into()).collect();
            (!lines.is_empty()).then_some((card.ticket.id, lines))
        })
        .collect();
    let mut activity_runs = BTreeSet::new();
    if show_activity {
        activity_runs.extend(runs.values().map(|run| run.id));
    }
    let visible_runs: BTreeSet<_> = runs.values().map(|run| run.id).collect();
    app.factory_flow.activity.retain(|id, _| visible_runs.contains(id));
    let orchestrating = orchestration_active(&s, project);
    let gaps = (lanes.len() - 1) as f32;
    let columns = lanes.len() as f32;
    let mut task = None;
    let mut sync_project = None;
    let _scroll = egui::ScrollArea::both()
        .id_salt(("factory-flow", project))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if needs_validation && validation_notice(ui) {
                crate::directs::create(app, project.unwrap());
            }
            let inline_activity = |state: &FlowState, run: &RunnerCommand| {
                show_activity && state.activity_lines(Some(run.id)).is_some()
            };
            let reserved_width = 2.0 * CANVAS_SIDE_INSET + design::FLOW_COLUMN_GAP * gaps;
            let width = ui
                .available_width()
                .max(design::FLOW_MIN_CARD_WIDTH * columns + reserved_width);
            let card_width = (width - reserved_width) / columns;
            let stride = card_width + design::FLOW_COLUMN_GAP;
            let preview_height = activity_height(ui);
            let card_heights: BTreeMap<_, _> = lanes.iter()
                .flat_map(|lane| lane.cards.iter().take(lane.shown_count(&app.factory_flow)))
                .map(|card| {
                    let width = card_width - if card.ticket.status.permits("accept") {
                        design::INTENT_ACCEPT_WIDTH + design::INTENT_ACCEPT_GAP
                    } else { 0.0 };
                    (card.ticket.id, card_height(ui, card, width)
                        + if runs.get(&card.ticket.id).is_some_and(|run| inline_activity(&app.factory_flow, run))
                            || show_activity && git_activity.contains_key(&card.ticket.id)
                        { preview_height } else { 0.0 }
                        + app.factory_flow.close_errors.get(&card.ticket.id)
                            .map_or(0.0, |error| close_error_height(ui, error, width)))
                })
                .collect();
            app.factory_flow.positions.retain(|id, _| card_heights.contains_key(id));
            app.factory_flow.visible.retain(|id, _| card_heights.contains_key(id));
            let lane_height = |lane: &Lane<'_>| {
                let count = lane.shown_count(&app.factory_flow);
                let cards_height = if count == 0 {
                    design::FLOW_CARD_SIZE.y + design::FLOW_CARD_GAP
                } else {
                    lane.cards.iter().take(count)
                        .map(|card| card_heights[&card.ticket.id] + design::FLOW_CARD_GAP)
                        .sum()
                };
                74.0 + cards_height
                    + if lane.cards.len() > design::FLOW_VISIBLE_CARDS {
                        46.0
                    } else {
                        0.0
                    }
            };
            let height = lanes
                .iter()
                .map(&lane_height)
                .fold(0.0, f32::max)
                + CANVAS_TOP + 8.0;
            let height = app.factory_flow.departures.values()
                .map(|ghost| ghost.position.y + ghost.size.y + design::FLOW_CARD_GAP + 8.0)
                .fold(height, f32::max);
            let (canvas, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
            let placements = lanes.each_ref().map(|lane| {
                let origin = canvas.min + egui::vec2(
                    CANVAS_SIDE_INSET + lane.stage as usize as f32 * stride,
                    CANVAS_TOP,
                );
                (lane, origin, lane_height(lane))
            });
            let clock = app.factory_flow.clock;
            let animate = app.online && app.factory_flow.animations_enabled();
            // Edges connect adjacent stages. Idle edges
            // stay quiet; only observed activity produces moving light packets.
            for pair in placements.windows(2) {
                let [(_, from, _), (next, to, _)] = pair else { unreachable!() };
                edge(
                    ui,
                    *from + egui::vec2(card_width, 26.0),
                    *to + egui::vec2(0.0, 26.0),
                    if next.stage == Stage::Result { GREEN } else { BLUE },
                    animate && next.cards.iter().any(Card::starting_execution),
                    clock,
                );
            }
            let mut cards = Vec::new();
            for (lane, origin, height) in placements {
                let header = Rect::from_min_size(origin, egui::vec2(card_width, HEADER_HEIGHT));
                let active = (lane.stage == Stage::Routing && orchestrating)
                    || lane.cards.iter().any(|c| c.active);
                ui.painter().rect_filled(
                    header,
                    10,
                    header_fill(active, animate, clock),
                );
                ui.painter().rect_stroke(
                    header,
                    10,
                    Stroke::new(1.0_f32, design::SEPARATOR_COLOR),
                    egui::StrokeKind::Inside,
                );
                let count = lane.cards.len();
                let title = match (lane.stage, implementation_capacity) {
                    (Stage::Execution, Some(capacity)) => crate::tr!("{} ({}/{}) · {} wartend",
                        lane.title, capacity.occupied, capacity.limit, capacity.waiting),
                    (Stage::Execution, None) if implementation_limit.is_some() =>
                        crate::tr!("{} ({} Intents) · Limit {}", lane.title, count, implementation_limit.unwrap()),
                    _ => format!("{} ({count})", lane.title),
                };
                text(
                    ui,
                    header.min + egui::vec2(12.0, 17.0),
                    lane.icon,
                    17.0,
                    ui.visuals().text_color(),
                    20.0,
                );
                text(
                    ui,
                    header.min + egui::vec2(38.0, 18.0),
                    &title,
                    14.0,
                    ui.visuals().text_color(),
                    header.width() - 50.0,
                );
                ui.interact(header,egui::Id::new(("flow-lane-caption",&lane.key)),Sense::hover())
                    .on_hover_text(&title);
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(("test-flow-lane", &lane.key)), header)
                });
                let expanded = app.factory_flow.expanded.contains(&lane.key);
                let shown = lane.shown_count(&app.factory_flow);
                if lane.cards.is_empty() {
                    text(
                        ui,
                        origin + egui::vec2(12.0, 92.0),
                        crate::tr!("Keine Intents"),
                        13.0,
                        MUTED,
                        card_width - 24.0,
                    );
                }
                let mut row_top = 74.0;
                for c in lane.cards.iter().take(shown) {
                    let target = origin - canvas.min
                        + egui::vec2(0.0, row_top);
                    let card_height = card_heights[&c.ticket.id];
                    row_top += card_height + design::FLOW_CARD_GAP;
                    let position = app.factory_flow.position(c.ticket.id, lane.stage, target,
                        changed[lane.stage as usize]);
                    let mut rect = Rect::from_min_size(
                        canvas.min + position,
                        egui::vec2(card_width, card_height),
                    );
                    app.factory_flow.visible.insert(c.ticket.id, DepartingCard {
                        ticket: c.ticket.clone(), position, size: rect.size(), since: clock, activity: None,
                    });
                    if let Some(&(since, amount)) = app.factory_flow.returning.get(&c.ticket.id) {
                        rect = rect.translate(egui::vec2(card_width * amount * (1.0 - app.factory_flow.progress(since)), 0.0));
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    cards.push((position.x != target.x, c, rect));
                }
                if lane.cards.len() > design::FLOW_VISIBLE_CARDS {
                    let rect = Rect::from_min_size(
                        origin + egui::vec2(0.0, height - 42.0),
                        egui::vec2(card_width, 38.0),
                    );
                    // Equal-width stacked rows, not variable-width buttons.
                    let toggle_label = if expanded { crate::tr!("Aufgabenstapel zuklappen") }
                        else { crate::tr!("Aufgabenstapel aufklappen") };
                    let response = ui
                        .interact(
                            rect,
                            ui.id().with(("flow-stack", &lane.key)),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(toggle_label);
                    for inset in [0.0, 4.0, 8.0] {
                        let r = rect
                            .translate(egui::vec2(0.0, inset))
                            .shrink2(egui::vec2(inset, 0.0));
                        ui.painter().rect_filled(
                            r,
                            6,
                            if response.hovered() {
                                design::HOVER_FILL
                            } else {
                                design::SEPARATOR_COLOR
                            },
                        );
                    }
                    text(
                        ui,
                        rect.min + egui::vec2(12.0, 10.0),
                        &if expanded {
                            crate::tr!("Weniger anzeigen").into()
                        } else {
                            crate::tr!("{} weitere Intents", lane.cards.len() - shown)
                        },
                        13.0,
                        ui.visuals().text_color(),
                        rect.width() - 24.0,
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            toggle_label,
                        )
                    });
                    if response.clicked() {
                        if expanded {
                            app.factory_flow.expanded.remove(&lane.key);
                        } else {
                            app.factory_flow.expanded.insert(lane.key.clone());
                        }
                        ui.ctx().request_repaint();
                    }
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new(("test-flow-stack", &lane.key)), rect)
                    });
                }
            }
            // Draw cards crossing lanes above the cards that make room for them.
            cards.sort_by_key(|&(crossing, _, _)| crossing);
            for (_, c, rect) in cards {
                let (rect, action_rect) = design::intent_card_action_rects(rect, c.ticket.status.permits("accept"));
                let accesses = app.models.factory.value.as_ref().map_or(&[][..], |settings| settings.accesses.as_slice());
                let run = runs.get(&c.ticket.id).copied();
                let activity = app.factory_flow.activity_lines(run.map(|r| r.id))
                    .or_else(||git_activity.get(&c.ticket.id).map(Vec::as_slice));
                let inline = run.filter(|run| inline_activity(&app.factory_flow, run)).map(|run|
                    (intent_run_role(run), last_lines(activity.unwrap_or_default(), ACTIVITY_ROWS)))
                    .or_else(|| show_activity.then(|| git_activity.get(&c.ticket.id))
                        .flatten().map(|lines| (crate::tr!("Git Merge"), last_lines(lines, ACTIVITY_ROWS))));
                let visual_activity = inline.map(|(role, lines)| (role.to_owned(), lines.to_vec()));
                // Child bounds never contribute translated animation geometry to the scroll area.
                let mut card_ui = ui.new_child(egui::UiBuilder::new().id_salt(("flow-card", c.ticket.id)).max_rect(rect));
                card_ui.set_clip_rect(ui.clip_rect().intersect(canvas));
                if let Some(&(since, amount)) = app.factory_flow.returning.get(&c.ticket.id) {
                    card_ui.set_opacity(1.0 - amount * (1.0 - app.factory_flow.progress(since)));
                }
                let mut body_rect = rect;
                if let Some(error) = app.factory_flow.close_errors.get(&c.ticket.id) {
                    body_rect.max.y -= close_error_height(&card_ui, error, rect.width());
                }
                let response = draw_card(&mut card_ui, &s, c, accesses, body_rect, rect.width(), inline, activity, animate, clock);
                if let Some(visual) = app.factory_flow.visible.get_mut(&c.ticket.id) {
                    visual.activity = visual_activity;
                }
                if let Some(error) = app.factory_flow.close_errors.get(&c.ticket.id) {
                    let error_rect = Rect::from_min_max(body_rect.left_bottom(), rect.right_bottom());
                    card_ui.painter().rect_filled(error_rect, 4, design::FLOW_TASK_FILL);
                    text(&card_ui, error_rect.min + egui::vec2(8.0, 4.0), error, 12.0, RED, error_rect.width() - 16.0);
                    card_ui.interact(error_rect, card_ui.id().with("close-error"), Sense::hover()).on_hover_text(error);
                }
                if let Some(button_rect) = action_rect {
                    let mut action_ui = card_ui.new_child(egui::UiBuilder::new()
                        .id_salt(("flow-accept", c.ticket.id)).max_rect(button_rect));
                    app.intent_accept_button(&mut action_ui, &s, c.ticket);
                }
                if response.hovered() {
                    activity_runs.extend(run.map(|r| r.id));
                }
                if c.ticket.status == TicketState::IntegrationQueued {
                    response.context_menu(|ui| {
                        if design::button(ui, egui::Button::new(crate::tr!("Zu Sync")), design::offline(app.online)).clicked() {
                            sync_project = Some(c.ticket.project_id);
                            ui.close();
                        }
                    });
                }
                if response.clicked() {
                    task = Some(c.ticket.id);
                }
            }
            for ghost in app.factory_flow.departures.values() {
                let progress = app.factory_flow.progress(ghost.since);
                let rect = Rect::from_min_size(canvas.min + ghost.position
                    + egui::vec2(ghost.size.x * progress, 0.0), ghost.size);
                let (rect, action_rect) = design::intent_card_action_rects(rect, ghost.ticket.status.permits("accept"));
                let mut ghost_ui = ui.new_child(egui::UiBuilder::new()
                    .id_salt(("flow-departure", ghost.ticket.id)).max_rect(rect));
                ghost_ui.set_clip_rect(ui.clip_rect().intersect(canvas));
                ghost_ui.disable();
                ghost_ui.set_opacity(1.0 - progress);
                draw_card(&mut ghost_ui, &s, &card(&s, &ghost.ticket), &[], rect,
                    rect.width(), ghost.activity.as_ref().map(|(role, lines)| (role.as_str(), lines.as_slice())),
                    None, false, clock);
                if let Some(button) = action_rect {
                    let mut action_ui = ghost_ui.new_child(egui::UiBuilder::new()
                        .id_salt(("flow-departure-accept", ghost.ticket.id)).max_rect(button));
                    design::intent_card_accept_action(&mut action_ui, icons::CHECK,
                        crate::views::intent_action_label(factory_protocol::IntentAction::Accept), None);
                }
                ui.ctx().request_repaint();
            }
        });
    #[cfg(test)]
    ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-flow-scroll-size"),
        (_scroll.content_size, _scroll.inner_rect.size())));
    #[cfg(test)]
    ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-flow-scroll-rect"), _scroll.inner_rect));
    poll_activity(ui, app, &s, activity_runs);
    if !app.factory_flow.returning.is_empty() { ui.ctx().request_repaint(); }
    if app.factory_flow.positions.values().any(|motion| motion.realtime
        && motion.at(app.factory_flow.dismissal_clock) != motion.to) {
        ui.ctx().request_repaint();
    }
    if let Some(project) = sync_project {
        app.set_project(Some(project));
        app.set_page(crate::model::Page::Synchronization);
    }
    if let Some(ticket) = task.and_then(|id| s.tickets.iter().find(|ticket| ticket.id == id)) {
        if let Some(command) = overview_question_command(&s, ticket) {
            app.view_intent_question(&s, ticket, command);
        } else {
            app.view_intent(ticket.id);
        }
    }
    // Animate observed work and transitions, not the mere existence of cards.
    // Static/acceptance views wake through backend events and App housekeeping.
    if app.online && app.factory_flow.animations_enabled()
        && (orchestrating || lanes.iter().any(|lane|
            lane.cards.iter().take(lane.shown_count(&app.factory_flow)).any(Card::has_continuous_animation))
            || app.factory_flow.moving())
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
}

fn overview_question_command<'a>(s: &'a Snapshot, ticket: &Ticket) -> Option<&'a RunnerCommand> {
    let command = task_command(s, ticket);
    s.questions.iter().find(|q| crate::model::visible_question(q)
        && (command.is_some_and(|c| c.id == q.command_id)
            || crate::model::question_intent(s, q).is_some_and(|intent| intent.id == ticket.id)))
        .and_then(|q| s.commands.iter().find(|c| c.id == q.command_id))
}

fn overview_git_commands<'a>(s: &'a Snapshot, ticket: &Ticket) -> &'a [String] {
    if ticket.status.permits("accept") {
        return &[];
    }
    s.intent_integration_activity.get(&ticket.id)
        .filter(|activity| activity.command.is_none())
        .map_or(&[], |activity| activity.git_commands.as_slice())
}

fn overview_activity_run<'a>(s: &'a Snapshot, ticket: &Ticket) -> Option<&'a RunnerCommand> {
    if ticket.status.permits("accept") {
        return None;
    }
    if let Some(activity) = s.intent_integration_activity.get(&ticket.id) {
        return activity.command.and_then(|id| s.commands.iter().find(|run| run.id == id));
    }
    current_intent_run(s, ticket).or_else(|| {
        // A newly assigned Implementer may not yet have reported OpenCode progress.
        let id = ticket.execution_command?;
        s.commands.iter().find(|c| c.id == id && c.kind == CommandKind::RunAgent
            && matches!(c.state, CommandState::Pending | CommandState::Accepted))
    })
}

fn close_error_height(ui: &egui::Ui, error: &str, width: f32) -> f32 {
    ui.painter().layout(error.to_owned(), FontId::proportional(12.0), RED, width - 16.0).size().y + 12.0
}

fn text(ui: &egui::Ui, position: Pos2, value: &str, size: f32, color: Color32, width: f32) {
    text_rows(ui, position, value, size, color, width, 1);
}

fn text_rows(
    ui: &egui::Ui,
    position: Pos2,
    value: &str,
    size: f32,
    color: Color32,
    width: f32,
    rows: usize,
) {
    text_font(
        ui,
        position,
        value,
        FontId::proportional(size),
        color,
        width,
        rows,
    );
}

fn text_font(
    ui: &egui::Ui,
    position: Pos2,
    value: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) {
    let galley = ui.painter().layout_job(design::elided_text_job(
        value.to_owned(),
        font,
        color,
        width.max(1.0),
        rows,
    ));
    ui.painter().galley(position, galley, color);
}

fn edge(ui: &egui::Ui, from: Pos2, to: Pos2, color: Color32, active: bool, clock: u64) {
    let mid = (from.x + to.x) * 0.5;
    let points = [from, Pos2::new(mid, from.y), Pos2::new(mid, to.y), to];
    ui.painter().add(egui::epaint::PathShape::line(
        points.to_vec(),
        Stroke::new(2.0_f32, design::SEPARATOR_COLOR),
    ));
    ui.painter().circle_filled(to, 3.0, design::SEPARATOR_COLOR);
    if active {
        let lengths: Vec<_> = points.windows(2).map(|p| p[0].distance(p[1])).collect();
        let total: f32 = lengths.iter().sum();
        for packet in 0..2 {
            let mut distance = ((clock as f32 / 2400.0 + packet as f32 * 0.5) % 1.0) * total;
            for (segment, length) in points.windows(2).zip(&lengths) {
                if distance <= *length {
                    let position = segment[0].lerp(segment[1], distance / length.max(1.0));
                    ui.painter()
                        .circle_filled(position, 6.0, color.gamma_multiply(0.12));
                    ui.painter().circle_filled(position, 2.8, color);
                    break;
                }
                distance -= length;
            }
        }
    }
}

const CARD_INSET:f32=design::FLOW_CARD_INSET as f32;
const CARD_PILL_TOP: f32 = 8.0;
const CARD_TITLE_TOP: f32 = CARD_PILL_TOP + design::FLOW_PILL_HEIGHT + 4.0;

fn card_title(ui:&egui::Ui,title:String,width:f32)->std::sync::Arc<egui::Galley> {
    ui.painter().layout_job(design::elided_text_job(
        title,
        FontId::proportional(design::FLOW_CARD_TITLE_SIZE),
        ui.visuals().text_color(),
        (width - 24.0).max(1.0),
        3,
    ))
}

fn card_height(ui: &egui::Ui, card: &Card<'_>, width: f32) -> f32 {
    let galley=card_title(ui,task_intent_text(card.ticket),width);
    if let Some(detail) = &card.runner_wait {
        return CARD_TITLE_TOP + galley.size().y + 6.0
            + runner_wait_text(ui, detail, width).size().y + 30.0;
    }
    let rows = galley.rows.len().clamp(1, 3);
    design::FLOW_CARD_SIZE.y - (3 - rows) as f32 * 16.0
}

fn runner_wait_text(ui: &egui::Ui, detail: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout(detail.to_owned(), FontId::proportional(design::FLOW_CARD_META_SIZE),
        MUTED, (width - 2.0 * CARD_INSET).max(1.0))
}

fn card_border_color(
    snapshot: &Snapshot,
    card: &Card<'_>,
    animate: bool,
    clock: u64,
) -> Color32 {
    let color = card.color(snapshot);
    let intensity = if card.waiting && animate {
        0.65 + 0.25 * (clock as f32 / 330.0).sin()
    } else if card.active || card.waiting || card.failure.is_some() || card.success {
        0.8
    } else {
        0.5
    };
    color.gamma_multiply(intensity)
}

const ACTIVITY_ROWS: usize = 3;
const TOOLTIP_ROWS: usize = 5;
const TOOLTIP_ACTIVITY_ROWS: usize = 10;
const ACTIVITY_PADDING: f32 = 6.0;
const ACTIVITY_HEADER_HEIGHT: f32 = 16.0;
const ACTIVITY_BOTTOM_MARGIN: f32 = 28.0;

fn activity_font() -> FontId {
    FontId::monospace(11.0)
}

fn activity_height(ui: &egui::Ui) -> f32 {
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&activity_font()));
    ACTIVITY_HEADER_HEIGHT + ACTIVITY_ROWS as f32 * row_height + 2.0 * ACTIVITY_PADDING + ACTIVITY_BOTTOM_MARGIN
}

fn last_lines(lines: &[PreviewLine], count: usize) -> &[PreviewLine] {
    &lines[lines.len().saturating_sub(count)..]
}

fn paint_activity_lines(ui: &egui::Ui, panel: Rect, lines: &[PreviewLine], font: FontId) {
    let inner = panel.shrink(ACTIVITY_PADDING);
    let painter = ui.painter().with_clip_rect(inner);
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let glyph_width = crate::conversation::activity_glyph_width(ui, &font);
    for (row, line) in lines.iter().enumerate() {
        let mut job = line.job.clone();
        for section in &mut job.sections {
            section.format.font_id.size = font.size;
            section.format.line_height = Some(row_height);
        }
        let galley = painter.layout_job(job);
        let mut start = inner.min + egui::vec2(0.0, row as f32 * row_height);
        if line.active {
            crate::conversation::paint_activity_spinner(ui, &painter, start, glyph_width, row_height);
            start.x += 2.0 * glyph_width;
        }
        painter.galley(start, galley, Color32::LIGHT_GRAY);
    }
}

fn tooltip_log(ui: &mut egui::Ui, lines: &[PreviewLine]) {
    let font = FontId::monospace(crate::conversation::CLI_FONT_SIZE);
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let (panel, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), lines.len() as f32 * row_height + 2.0 * ACTIVITY_PADDING),
        Sense::hover(),
    );
    ui.painter().rect_filled(panel, 5, Color32::BLACK);
    paint_activity_lines(ui, panel, lines, font);
}

fn draw_card(
    ui: &mut egui::Ui,
    s: &Snapshot,
    c: &Card<'_>,
    accesses: &[ModelAccess],
    rect: Rect,
    card_width:f32,
    activity: Option<(&str, &[PreviewLine])>,
    tooltip_activity: Option<&[PreviewLine]>,
    animate: bool,
    clock: u64,
) -> egui::Response {
    let response = ui
        .interact(
            rect,
            ui.id().with(("flow-task", c.ticket.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let at = |x, y| rect.min + egui::vec2(x, y);
    // Measure against the stable lane width, never rounded animated edges.
    let content_width=card_width-2.0*CARD_INSET;
    let status_pill_color = c.color(s);
    let status = c.status_label(s);
    let border_color = card_border_color(s, c, animate, clock);
    let fill = if response.hovered() || response.has_focus() { design::HOVER_FILL } else { design::tile_fill(design::FLOW_TASK_FILL) };
    ui.painter().extend(design::intent_card_shapes(rect, border_color, fill));
    let reference = &c.ticket.key;
    design::IntentCardPill::status(
        ui,
        reference,
        &status,
        status_pill_color,
        c.status_gear_angle(animate, clock),
        content_width,
    ).paint(ui, at(CARD_INSET, CARD_PILL_TOP));
    let title = task_intent_text(c.ticket);
    ui.painter().galley(at(CARD_INSET,CARD_TITLE_TOP),card_title(ui,title.clone(),card_width),
        ui.visuals().text_color());
    let actor = c.merge_activity().map_or_else(|| card_actor(s, c), str::to_owned);
    let profile = c.command
        .or_else(|| c.ticket.requested_session.and_then(|id|
            s.commands.iter().find(|command| command.id == id)))
        .and_then(|command| command.agent_spec.as_ref().map(|agent| &agent.profile))
        .or_else(|| s.projects.iter().find(|project| project.id == c.ticket.project_id)
            .map(|project| &project.profile));
    let model = profile.and_then(|profile| card_model_label(profile, accesses));
    let metadata = model.as_ref().map_or_else(|| actor.clone(), |model| format!("{actor} · {model}"));
    let activity_height = if activity.is_some() { activity_height(ui) } else { 0.0 };
    let body_height = rect.height() - activity_height;
    let milestones = intent_milestones(s, c.ticket);
    let milestone_rect = design::IntentMilestones::rect(rect.right() - CARD_INSET, rect.bottom() - 16.0);
    if let Some(detail) = &c.runner_wait {
        let title_height = card_title(ui, task_intent_text(c.ticket), card_width).size().y;
        ui.painter().galley(at(CARD_INSET, CARD_TITLE_TOP + title_height + 6.0),
            runner_wait_text(ui, detail, card_width), MUTED);
    } else { text(
        ui,
        at(12.0, body_height - 23.0),
        &metadata,
        design::FLOW_CARD_META_SIZE,
        MUTED,
        if activity.is_some() { content_width } else { content_width - design::IntentMilestones::WIDTH - 8.0 },
    ); }
    if let Some((agent, activity)) = activity {
        text(ui, at(CARD_INSET, body_height), agent, 11.0, MUTED, content_width);
        let panel = Rect::from_min_size(at(CARD_INSET, body_height + ACTIVITY_HEADER_HEIGHT),
            egui::vec2(content_width, activity_height - ACTIVITY_HEADER_HEIGHT - ACTIVITY_BOTTOM_MARGIN));
        ui.painter().rect_filled(panel, 5, Color32::BLACK);
        paint_activity_lines(ui, panel, activity, activity_font());
    }
    milestones.paint(ui, milestone_rect, animate && c.runner_wait.is_none());
    let response = response.on_hover_ui(|ui| {
        let width = (ui.ctx().content_rect().width() - 24.0).clamp(64.0, 440.0);
        ui.set_width(width);
        design::tooltip_title(ui, if reference.is_empty() { crate::tr!("Intent") } else { reference });
        design::IntentCardPill::status(ui, reference, &status, status_pill_color, None, width).show(ui);
        design::token_pill(ui, design::token_label(crate::model::task_tokens(s,c.ticket)).as_deref());
        ui.add(egui::Label::new(egui::RichText::new(
            intent_status_description(s,c.ticket)).color(status_pill_color)).wrap());
        if let Some(activity) = c.merge_activity() {
            ui.label(activity);
        }
        let prompt = task_intent_source(c.ticket);
        let prompt = if prompt.trim().is_empty() { c.ticket.title.as_str() } else { prompt };
        design::task_prompt_preview(ui, prompt, TOOLTIP_ROWS);
        ui.horizontal(|ui| {
            let runner_width = ui.available_width() * 0.5;
            let font = egui::TextStyle::Body.resolve(ui.style());
            let runner = ui.painter().layout_job(design::elided_text_job(
                crate::tr!("Runner: {}", actor), font.clone(), MUTED, runner_width, 1,
            ));
            ui.add(egui::Label::new(runner));
            ui.add(egui::Label::new(design::elided_text_job(
                crate::tr!("Modell: {}", model.as_deref().unwrap_or("—")), font, MUTED,
                ui.available_width(), 1,
            )));
        });
        if let Some(activity) = tooltip_activity {
            tooltip_log(ui, activity);
        }
    });
    response.widget_info(|| {
        let label = if reference.is_empty() {
            format!("{status} · {title}")
        } else {
            format!("{reference}: {status} · {title}")
        };
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{label} · {}", milestones.summary()),
        )
    });
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new(("test-flow-task", c.ticket.id)), rect));
    response
}

pub(crate) fn card_model_label(profile: &ExecutionProfile, accesses: &[ModelAccess]) -> Option<String> {
    let id = profile.provider_id.as_str();
    let provider = crate::model_settings::provider_name(accesses, id)
        .or_else(|| (!id.is_empty() && !id.starts_with("factory-")).then_some(id));
    match (profile.model_id.as_str(), provider) {
        ("", provider) => provider.map(str::to_owned),
        (model, Some(provider)) => Some(format!("{model} / {provider}")),
        (model, None) => Some(model.to_owned()),
    }
}

fn card_actor(s: &Snapshot, card: &Card<'_>) -> String {
    let project = s.projects.iter().find(|project| project.id == card.ticket.project_id);
    // The Orchestrator's host is not an execution placement decision. A fixed
    // Intent assignment is already final while title/MCP analysis is running.
    let runner_id = (card.stage == Stage::Routing).then_some(card.ticket.requested_runner).flatten()
        .or_else(|| card.command
        .map(|command| command.runner_id)
        .or_else(|| card.ticket.requested_session.and_then(|id|
            s.commands.iter().find(|command| command.id == id).map(|command| command.runner_id)))
        .or_else(|| s.streams.iter().rev()
            .find(|stream| stream.ticket_ids.contains(&card.ticket.id))
            .map(|stream| stream.runner_id)))
        .or(card.ticket.requested_runner)
        .or_else(|| project.and_then(|project| project.setup.as_ref().map(|setup| setup.runner_id)))
        .or_else(|| s.scheduler_policies.iter()
            .find(|policy| policy.project_id == card.ticket.project_id)
            .and_then(|policy| {
                let [id] = policy.runner_ids.as_slice() else { return None };
                Some(*id)
            }));
    if let Some(id) = runner_id {
        if let Some(name) = s.runner_names.get(&id) { return name.clone(); }
        return s.runners.iter()
            .find(|runner| runner.id == id)
            .map_or_else(|| crate::tr!("Unbekannter Runner").into(), |runner| runner.name.clone());
    }
    if s.scheduler_policies.iter().any(|policy|
        policy.project_id == card.ticket.project_id && !policy.runner_ids.is_empty())
    {
        "Auto Runner".into()
    } else {
        "Factory".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::{AMBER, RED}, model::{Page, task_bucket, TaskBucket}};
    use std::sync::Arc;

    #[test]
    fn preview_metadata_receipts_never_replace_native_text_with_a_permanent_loader() {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let root = snapshot.commands[0].id;
        snapshot.questions.truncate(1);
        let question = &mut snapshot.questions[0];
        question.state = QuestionState::Unknown;
        question.external.payload = serde_json::json!({"_factory_metadata_only":true});
        let entry = ArchivedMessage {
            sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: serde_json::json!({"id":"msg_final","type":"assistant",
                "content":[{"type":"text","text":"Erste Zeile\n\nZweite Zeile\n\nAbschlussantwort"}]}),
        };
        let before = app.tabs.len();
        let lines = crate::conversation::preview_lines(&mut app, root, vec![(root,Arc::new(entry))], 3);
        assert_eq!(lines.iter().map(|line|line.job.text.as_str()).collect::<Vec<_>>(),
            ["Erste Zeile","Zweite Zeile","Abschlussantwort"]);
        assert_eq!(app.tabs.len(),before,"A passive preview must not open a question tab");
        assert!(app.tabs.iter().all(|tab|tab.question_details_loading.is_empty()),
            "Overview rendering must not start question detail requests");
    }

    #[test]
    fn finished_realtime_motion_does_not_keep_repainting_after_an_offline_pause() {
        let mut flow = FlowState::default();
        flow.clock = 100;
        flow.dismissal_clock = 10_000;
        flow.positions.insert(TicketId::new(), Motion {
            stage: Stage::Result, from: Vec2::ZERO, to: Vec2::splat(10.0),
            since: 9_000, realtime: true,
        });
        assert!(!flow.moving(), "settled user-action motion uses the non-paused clock");
        flow.dismissal_clock = 9_001;
        assert!(flow.moving(), "an unfinished dismissal must still animate");
        flow.positions.values_mut().next().unwrap().realtime = false;
        flow.positions.values_mut().next().unwrap().since = 0;
        assert!(flow.moving(), "normal transitions use the paused workflow clock");
        flow.clock = 10_000;
        assert!(!flow.moving());
    }

    #[test]
    fn resting_overview_cards_do_not_request_continuous_animation_frames() {
        for count in [0, 1, 25] {
            let mut app = crate::tests::fixture();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.clear();
            snapshot.questions.clear();
            snapshot.commands[0].state = CommandState::Succeeded;
            let mut ticket = snapshot.tickets[0].clone();
            ticket.status = TicketState::TargetMainConfirmed;
            snapshot.tickets = (0..count).map(|index| {
                let mut ticket = ticket.clone();
                ticket.id = TicketId::new();
                ticket.key = format!("IDLE-{index}");
                ticket
            }).collect();
            let ctx = app.backend.context().clone();
            let mut delay = Duration::ZERO;
            for frame in 0..8 {
                if let Some(snapshot) = &app.snapshot {
                    app.factory_flow.observe(&app.server, snapshot, true, frame * 1_000);
                }
                let output = ctx.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440.0, 1232.0))),
                    time: Some(frame as f64), ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
                });
                delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            assert!(delay >= Duration::from_millis(200),
                "{count} resting cards must not create an animation loop: {delay:?}, {:?}",
                ctx.repaint_causes());
        }
    }

    #[test]
    fn working_overview_still_requests_animation_frames() {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.clear();
        snapshot.questions.clear();
        snapshot.tickets[0].status = TicketState::InProgress;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let ctx = app.backend.context().clone();
        for frame in 0..8 {
            app.factory_flow.observe(&app.server, app.snapshot.as_deref().unwrap(), true, frame * 1_000);
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440.0, 1232.0))),
                time: Some(frame as f64), ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
            });
            assert!(output.viewport_output[&egui::ViewportId::ROOT].repaint_delay <= Duration::from_millis(33));
        }
    }

    #[test]
    fn durable_runner_name_survives_absence_from_presence_without_fabricating_a_connection() {
        let app = crate::tests::fixture();
        let mut snapshot = app.snapshot.as_deref().unwrap().clone();
        let runner = snapshot.commands[0].runner_id;
        snapshot.runner_names.insert(runner, "Windows".into());
        snapshot.runners.clear();
        let mut ticket = snapshot.tickets[0].clone();
        ticket.status = TicketState::InProgress;
        ticket.execution_command = Some(snapshot.commands[0].id);
        assert_eq!(card_actor(&snapshot, &card(&snapshot, &ticket)), "Windows");
        assert!(snapshot.runners.is_empty(),"A durable name is not an online Runner");
    }

    #[test]
    fn fixed_runner_is_shown_during_orchestration_without_overriding_actual_execution() {
        let app = crate::tests::fixture();
        let mut snapshot = app.snapshot.as_deref().unwrap().clone();
        let mut selected = snapshot.runners[0].clone();
        selected.id = RunnerId::new();
        selected.name = "Selected Runner".into();
        let runner = selected.id;
        snapshot.runners.push(selected);
        let mut ticket = snapshot.tickets[0].clone();
        ticket.requested_runner = Some(runner);
        for status in [TicketState::Backlog, TicketState::Dispatching, TicketState::WaitingRunner] {
            ticket.status = status;
            assert_eq!(card_actor(&snapshot, &card(&snapshot, &ticket)), "Selected Runner");
        }
        // Once work is assigned, show the real execution rather than hiding a
        // discrepancy behind the requested assignment.
        ticket.status = TicketState::InProgress;
        ticket.execution_command = Some(snapshot.commands[0].id);
        let actual = snapshot.runners.iter().find(|r| r.id == snapshot.commands[0].runner_id).unwrap();
        assert_eq!(card_actor(&snapshot, &card(&snapshot, &ticket)), actual.name);
        ticket.status = TicketState::Dispatching;
        snapshot.runners.retain(|r| r.id != runner);
        assert_eq!(card_actor(&snapshot, &card(&snapshot, &ticket)), crate::tr!("Unbekannter Runner"));
    }

    #[test]
    fn validation_notice_uses_the_factory_script_not_the_legacy_test_command() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0].profile.test_command.clear();
        assert!(!missing_validation(&app, project), "No warning before the Factory inspected the script");
        app.project_picker.entry(project).or_default().validation_script = Some(true);
        assert!(!missing_validation(&app, project), "An existing validate.sh needs no legacy test command");
        app.project_picker.get_mut(&project).unwrap().validation_script = Some(false);
        assert!(missing_validation(&app, project));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0].profile.test_command = "cargo test".into();
        assert!(missing_validation(&app, project), "A legacy test command does not create validate.sh");
        assert!(!missing_validation(&app, ProjectId::new()));
    }

    #[test]
    fn validation_notice_is_orange_and_wraps_inside_a_narrow_area() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(320.0, 240.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, validation_notice);
        });
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("Kein Validate-Script") => Some(text),
            _ => None,
        }).unwrap();
        assert!(text.pos.x + text.galley.size().x <= 320.0);
        assert!(text.galley.job.sections.iter().all(|section| section.format.color == AMBER));
        let link = ctx.data_mut(|data| data.get_temp::<Rect>(egui::Id::new("test-validation-chat-link"))).unwrap();
        assert!(link.right() <= 320.0);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == AMBER.gamma_multiply(0.12)
                && rect.rect.contains_rect(link))));
    }

    #[test]
    fn validation_notice_chat_link_is_clickable() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let render = |events| {
            let mut clicked = false;
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 240.0))),
                events, ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    clicked |= validation_notice(ui);
                });
            });
            clicked
        };
        for _ in 0..3 { assert!(!render(vec![])); }
        let link = ctx.data_mut(|data| data.get_temp::<Rect>(egui::Id::new("test-validation-chat-link"))).unwrap();
        assert!(render(crate::tests::click_events(link.center())));
    }

    #[test]
    fn intent_milestone_states_follow_the_current_workflow() {
        use TicketState::*;
        for (state, completed, working) in [
            (Draft, 0, false), (Backlog, 1, false), (InProgress, 1, true),
            (ValidationQueued, 2, false), (Validating, 2, true), (ReworkQueued, 1, false),
            (IntegrationQueued, 3, false), (TargetMainPending, 3, true),
            (TargetMainConfirmed, 4, false), (WaitingAcceptance, 4, false), (Accepted, 5, false),
        ] {
            assert_eq!(state.completed_milestones(), completed, "{state:?}");
            assert_eq!(state.milestone_working(), working, "{state:?}");
        }
    }

    #[test]
    fn intent_milestones_are_bottom_right_and_only_active_icon_fades() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
        snapshot.tickets[0].status = TicketState::Validating;
        let card = card(&snapshot, &snapshot.tickets[0]);
        let icons = [icons::CLOCK, icons::GEAR_SIX, icons::SHIELD_CHECK, icons::PLUGS_CONNECTED, icons::CHECK_CIRCLE];
        for preview in [false, true] {
            let render = |time| {
                let mut bounds = Rect::NOTHING;
                let output = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let width = design::FLOW_MIN_CARD_WIDTH;
                        let height = card_height(ui, &card, width) + if preview { activity_height(ui) } else { 0.0 };
                        bounds = Rect::from_min_size(ui.cursor().min, egui::vec2(width, height));
                        draw_card(ui, &snapshot, &card, &[], bounds, width,
                            preview.then_some(("Reviewer", &[][..])), None, true, 0);
                    });
                });
                let expected = design::IntentMilestones::rect(bounds.right() - CARD_INSET, bounds.bottom() - 16.0);
                let mut found = Vec::new();
                for entry in output.shapes {
                    if let egui::Shape::Text(text) = entry.shape {
                        let center = text.visual_bounding_rect().center();
                        if expected.expand(1.0).contains(center) && icons.contains(&text.galley.job.text.as_str()) {
                            found.push((text.galley.job.text.clone(), text.pos.x, text.fallback_color));
                        }
                    }
                }
                assert!(found.windows(2).all(|pair| pair[0].1 < pair[1].1));
                assert_eq!(found.iter().map(|(icon, _, _)| icon.as_str()).collect::<Vec<_>>(), icons);
                found.into_iter().map(|(_, _, color)| color).collect::<Vec<_>>()
            };
            let start = if preview { 1.6 } else { 0.0 };
            let bright = render(start);
            let faded = render(start + 0.8);
            assert_eq!(bright, [GREEN, GREEN, BLUE, Color32::from_gray(128), Color32::from_gray(128)]);
            assert_eq!(faded, [bright[0], bright[1], BLUE.gamma_multiply(0.35), bright[3], bright[4]]);
        }
    }

    #[test]
    fn yolo_151_animated_card_keeps_title_wrap_at_the_width_boundary() {
        let app=crate::tests::fixture();
        let ctx=app.backend.context().clone();
        let mut snapshot=(**app.snapshot.as_ref().unwrap()).clone();
        snapshot.questions.clear();
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Running;
        let title="W".repeat(24);
        snapshot.tickets[0].title=title.clone();
        let card=card(&snapshot,&snapshot.tickets[0]);
        let mut boundary=0.0;
        let _=ctx.run(egui::RawInput::default(),|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{
                let unwrapped=card_title(ui,title.clone(),f32::INFINITY);
                let edge=unwrapped.rows[0].glyphs.last().unwrap().max_x();
                boundary=(edge-0.5).ceil()-0.5+2.0*CARD_INSET;
            });
        });
        // Card movement is applied by the lane layout, not draw_card's clock
        // (which only animates status icons). Exercise that actual translation.
        let motion=Motion {stage:Stage::Execution,from:egui::vec2(950.1,100.0),
            to:egui::vec2(951.4,100.0),since:0,realtime:false};
        let render=|width,clock|{
            let output=ctx.run(egui::RawInput {
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(1600.0,900.0))),
                ..Default::default()
            },|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    let rect=Rect::from_min_size(motion.at(clock).to_pos2(),
                        egui::vec2(width,card_height(ui,&card,width)));
                    draw_card(ui,&snapshot,&card,&[],rect,width,None,None,true,clock);
                });
            });
            output.shapes.iter().find_map(|entry|match &entry.shape {
                egui::Shape::Text(text) if text.galley.job.text==title=>Some((
                    text.pos.x,text.galley.rows.iter().map(|row|row.text()).collect::<Vec<_>>())),
                _=>None,
            }).unwrap()
        };
        assert_eq!(render(boundary-1.0,0).1.len(),2);
        assert_eq!(render(boundary+1.0,0).1.len(),1);
        let (initial,expected)=render(boundary,0);
        let mut moved=false;
        for clock in (100..2800).step_by(100) {
            let (x,rows)=render(boundary,clock);
            moved|=x!=initial;
            assert_eq!(rows,expected,"wrap changed at animation time {clock}");
        }
        assert!(moved);
    }

    #[test]
    fn task_tile_uses_the_ticket_reference_without_repeating_the_project_name() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
        snapshot.projects[0].name = "Project name only in tooltip".into();
        snapshot.tickets[0].key = "WOAI-7".into();
        let profile = &mut snapshot.commands[0].agent_spec.as_mut().unwrap().profile;
        profile.model_id = "gpt-5".into();
        profile.provider_id = "factory-openai-test".into();
        let accesses = [ModelAccess {
            id: profile.provider_id.clone(),
            name: "OpenAI Sub".into(),
            models: vec![profile.model_id.clone()],
            transports: Default::default(),
        }];
        assert_eq!(card_model_label(profile, &[]).as_deref(), Some("gpt-5"));
        let ticket = &snapshot.tickets[0];
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(ui.cursor().min, design::FLOW_CARD_SIZE);
                draw_card(ui, &snapshot, &card(&snapshot, ticket), &accesses, rect, design::FLOW_CARD_SIZE.x, None, None, false, 0);
            });
        });
        let mut text = vec![];
        for shape in output.shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        let status = card(&snapshot, ticket).status(&snapshot);
        assert!(text.contains(&format!("WOAI-7: {}", design::flow_status_text(&status))));
        assert!(text.iter().any(|value| value.contains("gpt-5 / OpenAI Sub")));
        assert!(!text.iter().any(|value| value.contains("factory-openai")));
        assert!(!text.iter().any(|value| value.contains("Project name only in tooltip")));
    }

    #[test]
    fn card_pill_combines_reference_and_status_with_optional_icon_and_ellipsis() {
        use crate::i18n::{Language, set_language};
        use egui::emath::GuiRounding as _;

        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        for (language, working) in [(Language::German, "Bearbeitung"), (Language::English, "Working")] {
            set_language(language);
            let long_reference = "W".repeat(60);
            let draft = crate::tr!("Entwurf");
            for (reference, status, expected, color, elided) in [
                ("YOLO-1234", crate::tr!("In Bearbeitung"), format!("YOLO-1234: {working}"), BLUE, false),
                (long_reference.as_str(), crate::tr!("In Bearbeitung"), format!("{long_reference}: {working}"), BLUE, true),
                ("YOLO-269", crate::tr!("Abgeschlossen"), format!("YOLO-269: {}", crate::tr!("Abgeschlossen")), GREEN, false),
                ("", draft, draft.to_owned(), MUTED, false),
            ] {
                let width = design::FLOW_MIN_CARD_WIDTH - 2.0 * CARD_INSET;
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        design::IntentCardPill::status(ui, reference, status, color, Some(0.3), width)
                            .paint(ui, ui.cursor().min);
                    });
                });
                let pills: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.rect.height() == design::FLOW_PILL_HEIGHT => Some(rect),
                    _ => None,
                }).collect();
                assert_eq!(pills.len(), 1);
                assert_eq!(pills[0].fill, design::pill_fill(color));
                let pill = pills[0].rect;
                let find_text = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                    _ => None,
                });
                let text = find_text(&expected).unwrap();
                assert_eq!(text.galley.elided, elided);
                assert_eq!(text.galley.rows.len(), 1);
                let text_ink = text.visual_bounding_rect();
                assert!(pill.width() <= width && pill.contains_rect(text_ink));
                let center_y = pill.round_to_pixels(output.pixels_per_point).center().y;
                assert!((text_ink.center().y - center_y).abs() * output.pixels_per_point <= 0.51,
                    "{expected} must be visually centered: {text_ink:?} in {pill:?}");
                if elided { assert_eq!(text.galley.rows[0].glyphs.last().unwrap().chr, '…'); }
                if color != MUTED {
                    let icon_ink = find_text(design::status_icon(color)).unwrap().visual_bounding_rect();
                    assert!(pill.contains_rect(icon_ink));
                    assert!(icon_ink.right() <= text_ink.left());
                    assert!((icon_ink.center().y - text_ink.center().y).abs() < 0.1,
                        "icon and label must share a visual center: {icon_ink:?} and {text_ink:?}");
                } else {
                    assert!(find_text(design::status_icon(color)).is_none());
                }
            }
        }
        set_language(Language::German);
    }

    #[test]
    fn overview_places_the_combined_pill_above_all_prompt_rows() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
        for width in [design::FLOW_MIN_CARD_WIDTH, 360.0] {
            for rows in 1..=4 {
                let ticket = &mut snapshot.tickets[0];
                ticket.intent_title = Some(["First line", "Second line", "Third line", "Fourth line"][..rows].join("\n"));
                ticket.key = "YOLO-1234".into();
                let card = card(&snapshot, &snapshot.tickets[0]);
                let title = task_intent_text(card.ticket);
                let mut tile = Rect::NOTHING;
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        tile = Rect::from_min_size(ui.cursor().min, egui::vec2(width, card_height(ui, &card, width)));
                        draw_card(ui, &snapshot, &card, &[], tile, width, None, None, false, 0);
                    });
                });
                let pill = output.shapes.iter().find_map(|entry| match &entry.shape {
                    egui::Shape::Rect(r) if r.rect.height() == design::FLOW_PILL_HEIGHT && tile.contains_rect(r.rect) => Some(r.rect),
                    _ => None,
                }).unwrap();
                let prompt = output.shapes.iter().find_map(|entry| match &entry.shape {
                    egui::Shape::Text(text) if text.galley.job.text == title => Some(text),
                    _ => None,
                }).unwrap();
                assert_eq!(prompt.galley.rows.len(), rows.min(3));
                assert_eq!(prompt.galley.elided, rows > 3);
                assert_eq!(prompt.pos, pill.left_bottom() + egui::vec2(0.0, 4.0));
                assert!(prompt.pos.y + prompt.galley.size().y <= tile.bottom() - 23.0);
            }
        }
    }

    #[test]
    fn task_tile_uses_the_assigned_stream_runner_without_an_active_command() {
        let mut snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let ticket = snapshot.tickets[0].id;
        snapshot.commands.clear();
        let tile = card(&snapshot, snapshot.tickets.iter().find(|task| task.id == ticket).unwrap());
        assert!(tile.command.is_none());
        assert_eq!(card_actor(&snapshot, &tile), "Test-Runner");
    }

    #[test]
    fn canonical_contract_controls_every_label_lane_and_archive() {
        use crate::i18n::{Language, set_language};
        for language in [Language::German, Language::English] {
            set_language(language);
            let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
            set_language(language);
            for &status in TicketState::ALL {
                s.tickets[0].status = status;
                s.tickets[0].state_changed_unix_ms = 1_000_000;
                // Deliberately conflicting legacy fields and stale command results
                // must never change the canonical contract.
                for note in ["", factory_protocol::DISCUSSION_OPEN_NOTE,
                    INTEGRATION_CONFIRMED_NOTE, INTEGRATION_WAITING_NOTE,
                    "Orchestrator entscheidet über die Session", "Question?"] {
                    s.tickets[0].routing_note = note.into();
                    s.tickets[0].draft = status != TicketState::Draft;
                    for command_state in [CommandState::Pending, CommandState::Accepted,
                        CommandState::Succeeded, CommandState::Failed] {
                        s.commands[0].state = command_state;
                        let label = if language == Language::German { status.label_de() } else { status.label_en() };
                        let tile = card(&s, &s.tickets[0]);
                        assert_eq!(tile.status(&s), label, "{}", status.code());
                        assert_eq!(tile.status_label(&s), label);
                        assert_eq!(intent_status_label(&s, &s.tickets[0]), label);
                        let tone_color = match status.pill_status() {
                            "inactive" => MUTED, "working" => BLUE, "user" => crate::app::PURPLE, "error" => RED,
                            "ready" => GREEN, "technical" if status.wait_yellow_after_ms().is_none() => BLUE,
                            "technical" => AMBER,
                            tone => panic!("Unknown canonical tone {tone}"),
                        };
                        assert_eq!(tile.color(&s), tone_color, "{} {language:?}", status.code());
                        assert_eq!(crate::views::intent_pill_color(status), tone_color);
                        let waiting = status.requires_attention()
                            && (status.permits("answer") || status.permits("implement"));
                        assert_eq!(tile.waiting, waiting);
                        assert_eq!(tile.failure.is_some(), !waiting && status.requires_attention()
                            && matches!(status.tone(), "warning" | "error"));
                        assert_eq!(task_bucket(&s, &s.tickets[0]),
                            if status.permits("accept") { TaskBucket::Current }
                            else if status.completed() || status == TicketState::Cancelled { TaskBucket::Archive }
                            else if status == TicketState::Draft { TaskBucket::Draft }
                            else { TaskBucket::Current });
                        let flow = FlowState::default();
                        let columns = lanes(&s, &flow, None);
                        let expected = match status.overview() {
                            IntentOverviewColumn::Orchestrator => Some(Stage::Routing),
                            IntentOverviewColumn::Implementer => Some(Stage::Execution),
                            IntentOverviewColumn::Validation => Some(Stage::Validation),
                            IntentOverviewColumn::Completed if status.permits("accept") => Some(Stage::Result),
                            IntentOverviewColumn::Completed | IntentOverviewColumn::Hidden => None,
                        };
                        for column in columns {
                            assert_eq!(column.cards.len(), usize::from(expected == Some(column.stage)),
                                "{} / {:?}", status.code(), column.stage);
                        }
                    }
                }
            }
        }
        set_language(Language::German);
    }

    #[test]
    fn canonical_state_cards_fit_small_and_large_windows_in_both_languages() {
        use crate::i18n::{Language, set_language};
        for language in [Language::German, Language::English] {
            set_language(language);
            for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
                let app = crate::tests::fixture();
                let ctx = app.backend.context().clone();
                let mut s = (*app.snapshot.unwrap()).clone();
                set_language(language);
                for &status in TicketState::ALL {
                    s.tickets[0].status = status;
                    let screen = Rect::from_min_size(Pos2::ZERO, size);
                    let output = ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let rect = Rect::from_min_size(ui.cursor().min, egui::vec2(360.0, design::FLOW_CARD_SIZE.y));
                            assert!(screen.contains_rect(rect));
                            draw_card(ui, &s, &card(&s, &s.tickets[0]), &[], rect, rect.width(), None, None, false, 0);
                        });
                    });
                    let ticket = &s.tickets[0];
                    let status_label = design::flow_status_text(task_display_status(&s, ticket));
                    let expected = if ticket.key.is_empty() { status_label.to_owned() } else { format!("{}: {status_label}", ticket.key) };
                    let fill = design::pill_fill(crate::views::intent_pill_color(status));
                    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Rect(rect) if rect.fill == fill)),
                        "Canonical status tone missing for {} / {language:?} / {size:?}", status.code());
                    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == expected => Some(text),
                        _ => None,
                    }).unwrap_or_else(|| panic!("Missing {} label at {size:?}", status.code()));
                    if text.galley.elided {
                        assert_eq!(text.galley.rows[0].glyphs.last().unwrap().chr, '…');
                    }
                    assert!(screen.contains_rect(text.galley.rect.translate(text.pos.to_vec2())));
                }
            }
        }
        set_language(Language::German);
    }

    #[test]
    fn integration_activity_replaces_previous_overview_run() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let ticket = s.tickets[0].id;
        let run = s.commands[0].id;
        s.tickets[0].execution_command = Some(run);
        s.tickets[0].status = TicketState::InProgress;
        s.intent_integration_activity.insert(ticket, factory_protocol::desktop_reads::IntegrationPreview {
            command: Some(run),
            git_commands: vec!["git status".into()],
        });
        assert_eq!(overview_activity_run(&s, &s.tickets[0]).unwrap().id, run);
        assert!(overview_git_commands(&s, &s.tickets[0]).is_empty());
        s.intent_integration_activity.get_mut(&ticket).unwrap().command = None;
        assert!(overview_activity_run(&s, &s.tickets[0]).is_none());
        assert_eq!(overview_git_commands(&s, &s.tickets[0]), &["git status".to_owned()]);
        for status in [TicketState::WaitingAcceptance, TicketState::TargetMainConfirmed] {
            s.tickets[0].status = status;
            assert!(overview_activity_run(&s, &s.tickets[0]).is_none());
            assert!(overview_git_commands(&s, &s.tickets[0]).is_empty());
        }
    }

    #[test]
    fn integration_preview_uses_its_own_integrator_instead_of_the_implementer() {
        use factory_protocol::desktop_reads::IntegrationPreview;
        let mut s=(*crate::tests::fixture().snapshot.unwrap()).clone();
        let id=s.tickets[0].id;
        s.tickets[0].execution_command=Some(s.commands[0].id);
        s.tickets[0].status=TicketState::IntegrationRetry;
        s.intent_integration_activity.insert(id,IntegrationPreview {
            command:None,git_commands:vec!["$ git merge-tree --write-tree base source".into()]});
        assert!(overview_activity_run(&s,&s.tickets[0]).is_none(),"Git work must never show stale Implementer output");
        let mut integrator=s.commands[0].clone();
        integrator.id=CommandId::new();
        integrator.agent_spec.as_mut().unwrap().role=MERGER_ROLE.into();
        let command=integrator.id;
        s.commands.push(integrator);
        s.tickets[0].status=TicketState::IntegrationAgentMerge;
        s.intent_integration_activity.get_mut(&id).unwrap().command=Some(command);
        assert_eq!(overview_activity_run(&s,&s.tickets[0]).unwrap().id,command);
        s.tickets[0].status=TicketState::TargetMainConfirmed;
        assert!(overview_activity_run(&s,&s.tickets[0]).is_none());
    }

    #[test]
    fn overview_tile_renders_git_commands_then_the_integrator_transcript() {
        use factory_protocol::desktop_reads::IntegrationPreview;
        let mut app=crate::tests::fixture();
        app.settings.page=Page::Overview;
        app.settings.hide_overview_session_activity=false;
        app.factory_flow.motion=false;
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.tickets.truncate(1);
        let ticket=s.tickets[0].id;
        s.tickets[0].execution_command=Some(s.commands[0].id);
        s.tickets[0].status=TicketState::IntegrationRetry;
        s.intent_integration_activity.insert(ticket,IntegrationPreview {
            command:None,git_commands:vec!["$ git merge-tree --write-tree base source".into()]});
        let size=egui::vec2(1600.0,1000.0);
        let _=frame(&mut app,size,vec![]);
        let output=frame(&mut app,size,vec![]);
        let text=|output:&egui::FullOutput|output.shapes.iter().filter_map(|entry|match &entry.shape {
            egui::Shape::Text(t)=>Some(t.galley.job.text.clone()),_=>None,
        }).collect::<Vec<_>>();
        let lines=text(&output);
        assert!(lines.iter().any(|line|line=="$ git merge-tree --write-tree base source"),"{lines:?}");
        assert!(lines.iter().any(|line|line=="Git Merge"),"{lines:?}");
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut integrator=s.commands[0].clone();
        integrator.id=CommandId::new();
        integrator.agent_spec.as_mut().unwrap().role=MERGER_ROLE.into();
        let command=integrator.id;
        s.commands.push(integrator);
        s.tickets[0].status=TicketState::IntegrationAgentMerge;
        s.intent_integration_activity.get_mut(&ticket).unwrap().command=Some(command);
        app.factory_flow.activity.entry(command).or_default().lines=vec![
            LayoutJob::simple("Resolving merge conflict".into(),activity_font(),Color32::LIGHT_GRAY,f32::INFINITY).into()];
        let output=frame(&mut app,size,vec![]);
        let lines=text(&output);
        assert!(lines.iter().any(|line|line=="Integrator"),"{lines:?}");
        assert!(lines.iter().any(|line|line=="Resolving merge conflict"),"{lines:?}");
        assert!(!lines.iter().any(|line|line=="$ git merge-tree --write-tree base source"),"{lines:?}");
    }

    #[test]
    fn acceptance_never_exposes_overview_activity_but_keeps_the_session() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.tickets[0].execution_command = Some(s.commands[0].id);
        s.tickets[0].status = TicketState::InProgress;
        assert!(overview_activity_run(&s, &s.tickets[0]).is_some());
        for status in [TicketState::WaitingAcceptance, TicketState::TargetMainConfirmed] {
            s.tickets[0].status = status;
            assert!(current_intent_run(&s, &s.tickets[0]).is_some());
            assert!(overview_activity_run(&s, &s.tickets[0]).is_none());
        }
    }

    #[test]
    fn technical_completion_stays_in_overview_until_acceptance() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.questions.clear();
        s.tickets[0].execution_command=Some(s.commands[0].id);
        s.commands[0].agent_spec.as_mut().unwrap().role=MERGER_ROLE.into();
        s.commands[0].state=CommandState::Succeeded;
        s.commands[0].result=Some(CommandOutput::Agent {agent:AgentProgress {
            session_id:s.commands[0].session_id(),message_id:agent_message_id(s.commands[0].id),
            phase:AgentPhase::Succeeded,summary:INTEGRATION_WAITING_NOTE.into(),
        }});
        let wall=1_000_000;
        let mut flow=FlowState::default();
        s.tickets[0].status=TicketState::Validating;
        flow.observe("server",&s,true,wall-1);
        assert_eq!(lanes(&s,&flow,None)[Stage::Validation as usize].cards.len(),1);
        // Server evidence must not depend on translating or recognizing prose.
        s.tickets[0].routing_note="Verified by the configured destination".into();
        s.tickets[0].state_changed_unix_ms=wall;
        for status in [TicketState::WaitingAcceptance, TicketState::TargetMainConfirmed] {
            s.tickets[0].status=status;
            for elapsed in [0,119_999,120_000,86_400_000] {
                flow.observe("server",&s,true,wall+elapsed);
                let columns=lanes(&s,&flow,None);
                assert!(columns[Stage::Validation as usize].cards.is_empty());
                assert_eq!(columns[Stage::Result as usize].cards.len(),1);
                assert!(columns[Stage::Result as usize].cards[0].success);
                assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Current);
            }
        }
        s.tickets[0].status=TicketState::Accepted;
        assert!(lanes(&s,&flow,None).iter().all(|lane|lane.cards.is_empty()));
        assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
    }

    #[test]
    fn confirmed_factory_integration_outranks_stale_publication_executions() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.tickets[0].status = TicketState::Done;
        s.tickets[0].routing_note = INTEGRATION_CONFIRMED_NOTE.into();
        s.tickets[0].execution_command = Some(s.commands[0].id);
        for role in [MERGER_ROLE, APPROVED_PUBLICATION_ROLE, "implementer"] {
            s.commands[0].agent_spec.as_mut().unwrap().role = role.into();
            s.commands[0].state = CommandState::Succeeded;
            s.commands[0].result = Some(CommandOutput::Agent { agent: AgentProgress {
                session_id: s.commands[0].session_id(),
                message_id: agent_message_id(s.commands[0].id),
                phase: AgentPhase::Succeeded,
                summary: INTEGRATION_WAITING_NOTE.into(),
            }});
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
            assert_eq!(tile.stage, Stage::Result);
            assert_eq!(tile.status(&s), crate::tr!("Abgeschlossen"));
            assert!(tile.success && !tile.working && !tile.waiting);
        }
        s.tickets[0].status = TicketState::IntegrationQueued;
        s.tickets[0].routing_note = INTEGRATION_WAITING_NOTE.into();
        assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Current);
        assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Validation);
    }

    #[test]
    fn queued_reimplementation_outranks_the_previous_merger_phase() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.questions.clear();
        s.tickets[0].status = TicketState::ReworkQueued;
        s.tickets[0].execution_command = Some(s.commands[0].id);
        for role in [MERGER_ROLE, APPROVED_PUBLICATION_ROLE] {
            s.commands[0].agent_spec.as_mut().unwrap().role = role.into();
            s.commands[0].state = CommandState::Failed;
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.stage, Stage::Routing);
            assert!(!tile.success);
            assert!(tile.failure.is_none() && !tile.waiting);
            assert_eq!(tile.status(&s), TicketState::ReworkQueued.label_de());
        }
    }

    #[test]
    fn three_running_intents_and_three_waiting_intents_do_not_make_six_implementers() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.questions.clear();
        let template = s.tickets[0].clone();
        s.tickets.clear();
        for status in [TicketState::InProgress, TicketState::InProgress, TicketState::InProgress,
            TicketState::ReworkQueued, TicketState::ReworkQueued, TicketState::RecoveryQueued] {
            let mut ticket = template.clone();
            ticket.id = TicketId::new();
            ticket.status = status;
            s.tickets.push(ticket);
        }
        let columns = lanes(&s, &FlowState::default(), Some(template.project_id));
        assert_eq!(columns[0].cards.len(), 3);
        assert_eq!(columns[1].cards.len(), 3);
        assert_eq!(columns.iter().map(|lane| lane.cards.len()).sum::<usize>(), 6,
            "Queued intents must remain visible, not disappear behind a count limit");
    }

    #[test]
    fn unreachable_publication_runner_has_short_pill_and_full_blocker_not_git_activity() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut s = (**app.snapshot.as_ref().unwrap()).clone();
        s.questions.clear();
        s.tickets[0].status = TicketState::IntegrationQueued;
        s.tickets[0].key = "YOLO-707".into();
        s.tickets[0].state_changed_unix_ms = 1_000_000;
        s.runners[0].name = "Windows".into();
        s.runners[0].connection = ConnectionState::Unreachable;
        let source = s.commands[0].id;
        s.commands[0].state = CommandState::Succeeded;
        let mut publication = s.commands[0].clone();
        publication.id = CommandId::new();
        publication.state = CommandState::Accepted;
        let spec = publication.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
        s.tickets[0].execution_command = Some(publication.id);
        s.commands.push(publication);
        // The transcript still belongs to the source, not the live merger.
        assert_eq!(current_intent_run(&s, &s.tickets[0]).unwrap().id, source);
        let tile = card(&s, &s.tickets[0]);
        let detail = "Wartet auf Runner „Windows“ – nicht erreichbar. Review freigegeben; Integration ausstehend.";
        assert_eq!(tile.status_label(&s), "Wartet auf Runner");
        assert_eq!(intent_status_description(&s, &s.tickets[0]), detail);
        assert_eq!(tile.stage, Stage::Validation);
        assert!(!tile.active && !tile.working);
        assert_eq!(tile.status_gear_angle(true, 300), None);
        assert_eq!(tile.merge_activity(), None);
        assert_eq!(tile.attention_at(1_000_001), FactoryAttention::WaitingNormal);
        assert_eq!(tile.attention_at(1_060_000), FactoryAttention::Waiting);

        for width in [240.0, 480.0] {
            let mut bounds = Rect::NOTHING;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    bounds = Rect::from_min_size(ui.cursor().min, egui::vec2(width, card_height(ui, &tile, width)));
                    draw_card(ui, &s, &tile, &[], bounds, width, None, None, true, 0);
                });
            });
            let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == detail => Some(text),
                _ => None,
            }).expect("full blocker is visible on the card, not only in its tooltip");
            assert!(!text.galley.elided);
            assert!(text.pos.x + text.galley.size().x <= bounds.right() - CARD_INSET + 0.1);
            assert!(text.pos.y + text.galley.size().y <= bounds.bottom() - 28.0);
            assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.job.text.contains("Git prüft die Übernahme"))));
        }
        let mut other = s.runners[0].clone();
        other.id = RunnerId::new();
        other.connection = ConnectionState::Online;
        s.commands[0].runner_id = other.id;
        s.commands[0].state = CommandState::Accepted;
        s.runners.push(other);
        assert_eq!(task_display_status(&s, &s.tickets[0]), crate::tr!("Wartet auf Runner"),
            "a reused source session does not own the publication's placement");
        s.commands[0].state = CommandState::Succeeded;
        s.runners[0].connection = ConnectionState::Online;
        assert_eq!(task_display_status(&s, &s.tickets[0]), TicketState::IntegrationQueued.label_de());
        assert!(crate::model::intent_runner_wait_description(&s, &s.tickets[0]).is_none());
        s.runners[0].connection = ConnectionState::Unreachable;
        for status in [TicketState::InternalFailure, TicketState::ImplementationNeedsReply,
            TicketState::WaitingAcceptance, TicketState::Cancelled] {
            s.tickets[0].status = status;
            assert_eq!(task_display_status(&s, &s.tickets[0]), status.label_de());
        }
        s.tickets[0].status = TicketState::IntegrationQueued;
        s.commands[1].state = CommandState::Succeeded;
        assert!(crate::model::intent_waiting_runner(&s, &s.tickets[0]).is_none());
    }

    #[test]
    fn publication_and_snapshot_recovery_stay_in_validation() {
        let mut snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
        snapshot.tickets[0].status = TicketState::IntegrationQueued;
        snapshot.tickets[0].execution_command = Some(snapshot.commands[0].id);
        snapshot.commands[0].state = CommandState::Pending;
        snapshot.commands[0].agent_progress = None;
        snapshot.questions.clear();
        snapshot.commands[0].agent_spec.as_mut().unwrap().role = APPROVED_PUBLICATION_ROLE.into();
        let tile = card(&snapshot, &snapshot.tickets[0]);
        assert_eq!(tile.stage, Stage::Validation);
        assert_eq!(tile.status_label(&snapshot), TicketState::IntegrationQueued.label_de());

        snapshot.commands[0].agent_spec.as_mut().unwrap().role.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        let command = &mut snapshot.commands[0];
        command.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Succeeded,
            summary: PUBLICATION_BLOCKED_PREFIX.into(),
        }});
        snapshot.tickets[0].routing_note = INTEGRATION_RETRY_NOTE.into();
        snapshot.tickets[0].status = TicketState::IntegrationRetry;
        let tile = card(&snapshot, &snapshot.tickets[0]);
        assert_eq!(tile.stage, Stage::Validation);
        assert!(tile.failure.is_none());
        assert_eq!(tile.status_label(&snapshot), TicketState::IntegrationRetry.label_de());

        snapshot.tickets[0].routing_note = SNAPSHOT_RETRY_NOTE.into();
        snapshot.tickets[0].status = TicketState::SnapshotRetry;
        let tile = card(&snapshot, &snapshot.tickets[0]);
        assert_eq!(tile.stage, Stage::Validation);
        assert!(tile.failure.is_none());
        assert!(!tile.working);
        assert_eq!(tile.status(&snapshot), TicketState::SnapshotRetry.label_de());
        snapshot.tickets[0].status = TicketState::RecoveryQueued;
        assert_eq!(card(&snapshot, &snapshot.tickets[0]).stage, Stage::Routing);
        snapshot.tickets[0].status = TicketState::Validating;
        snapshot.tickets[0].routing_note.clear();
        if let Some(CommandOutput::Agent { agent }) = &mut snapshot.commands[0].result {
            agent.summary = PUBLICATION_PREPARED_PREFIX.into();
        }
        assert_eq!(card(&snapshot, &snapshot.tickets[0]).stage, Stage::Validation);
    }

    fn complete(s: &mut Snapshot) {
        s.questions.clear();
        s.commands[0].state = CommandState::Succeeded;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        s.tickets[0].status = TicketState::Done;
    }

    #[test]
    fn completed_diagnosis_reaches_results_even_when_its_session_has_new_work() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        complete(&mut s);
        let command = &mut s.commands[0];
        command.workspace_spec = Some(WorkspaceSpec {
            setup: Some(ProjectSetup {
                repository_source: "/repo".into(), runner_id: command.runner_id,
                repository_path: String::new(), service_registration: String::new(), harness: None,
            }),
            target_git: None, checkpoint: None, project_id: s.tickets[0].project_id,
            branch: "factory/test".into(), base_branch: "main".into(),
        });
        command.result = Some(CommandOutput::Agent { agent: AgentProgress {
            summary: PUBLICATION_PREPARED_PREFIX.into(), ..command.agent_progress.clone().unwrap()
        }});
        let source = command.id;
        assert!(command_publication_unconfirmed(command));
        s.tickets[0].execution_command = Some(source);
        for later_work in [false, true] {
            if later_work {
                let mut next = s.commands[0].clone();
                next.id = CommandId::new();
                next.state = CommandState::Accepted;
                next.result = None;
                next.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
                next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
                    root_command_id: source, previous_command_id: source,
                });
                let mut ticket = s.tickets[0].clone();
                ticket.id = TicketId::new();
                ticket.status = TicketState::InProgress;
                ticket.execution_command = Some(next.id);
                s.commands.push(next);
                s.tickets.push(ticket);
            }
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.stage, Stage::Result);
            assert!(tile.success);
            assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
        }
    }

    #[test]
    fn reopened_discussion_is_in_the_implementer_column_before_runner_assignment() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.commands.clear();
        let ticket = &mut s.tickets[0];
        ticket.status = TicketState::DiscussionQueued;
        ticket.execution_command = None;
        ticket.routing_note = factory_protocol::DISCUSSION_OPEN_NOTE.into();
        assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
    }

    #[test]
    fn discussion_handoff_stays_in_implementation_during_startup() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.questions.clear();
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        s.tickets[0].status = TicketState::InProgress;
        s.tickets[0].routing_note = factory_protocol::IMPLEMENT_DISCUSSION.into();
        s.tickets[0].execution_command = Some(s.commands[0].id);
        for (kind, state, status) in [
            (CommandKind::PrepareWorkspace, CommandState::Pending, TicketState::ImplementationPreparing),
            (CommandKind::PrepareWorkspace, CommandState::Succeeded, TicketState::ImplementationPreparing),
            (CommandKind::RunAgent, CommandState::Pending, TicketState::ImplementationStarting),
            (CommandKind::RunAgent, CommandState::Accepted, TicketState::InProgress),
        ] {
            s.commands[0].kind = kind;
            s.commands[0].state = state;
            s.tickets[0].status = status;
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.stage, Stage::Execution);
            assert_eq!(tile.status(&s), status.label_de());
        }
    }

    #[test]
    fn stage_mapping_uses_real_assignments_and_preserves_question_and_error_locations() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        s.tickets[0].status = TicketState::ImplementationNeedsReply;
        let c = card(&s, &s.tickets[0]);
        assert_eq!(c.stage, Stage::Execution);
        assert!(c.waiting && !c.active);
        assert_eq!(c.status(&s), TicketState::ImplementationNeedsReply.label_de());
        s.questions.clear();
        s.tickets[0].status = TicketState::InProgress;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        assert!(card(&s, &s.tickets[0]).active);
        s.commands[0].state = CommandState::Pending;
        s.tickets[0].status = TicketState::ImplementationQueued;
        assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
        assert!(!card(&s, &s.tickets[0]).active);
        s.commands[0].state = CommandState::Failed;
        s.tickets[0].status = TicketState::HandoffBlocked;
        assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
        assert_eq!(card(&s, &s.tickets[0]).failure, Some(TicketState::HandoffBlocked.label_de()));
        s.commands[0].kind = CommandKind::PrepareWorkspace;
        s.tickets[0].status = TicketState::DispatchBlocked;
        assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
        s.tickets[0].draft = true;
        s.tickets[0].status = TicketState::Draft;
        assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Routing);
        assert!(!card(&s, &s.tickets[0]).active);
    }

    #[test]
    fn pending_merger_stays_in_validation_and_names_the_missing_runner_capability() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        s.questions.clear();
        let c = &mut s.commands[0];
        c.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
        c.state = CommandState::Pending;
        s.tickets[0].execution_command = Some(c.id);
        s.tickets[0].status = TicketState::IntegrationQueued;
        let flow = FlowState::default();
        let lane = lanes(&s, &flow, None).into_iter().find(|lane| lane.stage == Stage::Validation).unwrap();
        assert_eq!(lane.cards.len(), 1);
        assert_eq!(crate::model::merger_pending_status(&s, &s.commands[0]), Some(crate::tr!("Runner unterstützt Merger nicht")));
        drop(lane);
        s.runners[0].capabilities.push(MERGER_CAPABILITY.into());
        let queued = card(&s, &s.tickets[0]);
        assert_eq!(queued.status_label(&s), TicketState::IntegrationQueued.label_de());
        assert_eq!(queued.color(&s), AMBER);
        let project = s.tickets[0].project_id;
        // The Intents navigation counts drafts only, not queued integrations.
        assert_eq!(crate::views::project_navigation_badges(&s, project, Page::Tasks),
            (vec![], String::new()));
        assert_eq!(crate::views::project_navigation_badges(&s, project, Page::Merger).0,
            [(1, AMBER)]);
    }

    #[test]
    fn manually_completed_intent_leaves_validation_without_resolving_its_shared_stream() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        s.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
        s.commands[0].state = CommandState::Failed;
        s.tickets[0].status = TicketState::MergerExhausted;
        let mut other = s.tickets[0].clone();
        other.id = TicketId::new();
        let completed = s.tickets[0].id;
        let still_blocked = other.id;
        s.streams[0].ticket_ids.push(other.id);
        s.tickets.push(other);
        let mut flow = FlowState::default();
        assert_eq!(lanes(&s, &flow, None)[Stage::Validation as usize].cards.len(), 2);

        s.tickets[0].status = TicketState::TargetMainConfirmed;
        s.tickets[0].state_changed_unix_ms = 200_000;
        flow.observe("test", &s, true, 200_000);
        let visible = lanes(&s, &flow, None);
        let blocked = &visible[Stage::Validation as usize].cards;
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].ticket.id, still_blocked);
        let done = &visible[Stage::Result as usize].cards;
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].ticket.id, completed);
        let result = card(&s, &s.tickets[0]);
        assert_eq!(result.stage, Stage::Result);
        assert!(result.success && result.failure.is_none() && !result.waiting && !result.active);
        assert_eq!(result.color(&s), crate::app::PURPLE);
        let archived = Default::default();
        assert!(crate::model::session_archived_for_page(&s, &s.commands[0], Page::Merger, 0, &archived));
        assert_eq!(s.commands[0].state, CommandState::Failed);
    }

    #[test]
    fn completed_diagnosis_reaches_results_without_workspace_publication() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        complete(&mut s);
        let command = &mut s.commands[0];
        command.workspace_spec = Some(WorkspaceSpec {
            setup: Some(ProjectSetup {
                repository_source: "/repo".into(),
                runner_id: command.runner_id,
                repository_path: String::new(),
                service_registration: String::new(),
                harness: None,
            }),
            target_git: None,
            checkpoint: None,
            project_id: s.tickets[0].project_id,
            branch: "factory/test".into(),
            base_branch: "main".into(),
        });
        command.result = Some(CommandOutput::Agent { agent: AgentProgress {
            summary: PUBLICATION_PREPARED_PREFIX.into(),
            ..command.agent_progress.clone().unwrap()
        }});
        assert!(command_publication_unconfirmed(command));
        s.tickets[0].execution_command = Some(command.id);
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Result);
        assert!(tile.success);
    }

    #[test]
    fn validation_and_priority_rework_keep_successful_executor_out_of_results() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        complete(&mut s);
        for (status, expected) in [(TicketState::Validating, Stage::Validation),
            (TicketState::ReworkQueued, Stage::Routing), (TicketState::Done, Stage::Result)] {
            s.tickets[0].status = status;
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.stage, expected);
            assert_eq!(tile.success, status == TicketState::Done);
        }
    }

    #[test]
    fn finalizing_stays_blue_in_execution_until_factory_confirms_success() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Finalizing;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Execution);
        assert_eq!(tile.status(&s), TicketState::InProgress.label_de());
        assert_eq!(tile.color(&s), BLUE);
        assert!(!tile.success);

        s.questions.clear();
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Unknown;
        s.tickets[0].status = TicketState::ImplementationWaitingRunner;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), TicketState::ImplementationWaitingRunner.label_de());
        assert_eq!(tile.color(&s), AMBER);

        complete(&mut s);
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Result);
        assert!(tile.success);
    }

    #[test]
    fn queued_intent_stays_in_orchestrator_when_waiting_for_session() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        s.commands.clear();
        s.questions.clear();
        s.tickets[0].status = TicketState::Backlog;
        s.tickets[0].execution_command = None;
        s.tickets[0].routing_note = "Wartet auf Orchestrator".into();
        let flow = FlowState::default();
        let visible = lanes(&s, &flow, None);
        let queued = &visible[Stage::Routing as usize].cards;
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].status_label(&s), crate::tr!("Eingereiht"));

        for note in [
            "Orchestrator: vorhandene Session. Passende Vorarbeit",
            "Wartet auf erfolgreichen Abschluss der ausgewaehlten Session",
            "Session wartet auf Abschluss/Archiv",
            "Fortsetzung wartet auf Tokenbudget",
        ] {
            s.tickets[0].routing_note = note.into();
            s.tickets[0].status = TicketState::WaitingSession;
            let visible = lanes(&s, &flow, None);
            let [tile] = visible[Stage::Routing as usize].cards.as_slice() else {
                panic!("{note}: expected one Orchestrator card");
            };
            assert_eq!(tile.ticket.id, s.tickets[0].id);
            assert_eq!(tile.status(&s), TicketState::WaitingSession.label_de());
            assert!(!tile.active);
        }
    }

    #[test]
    fn opencode_initialization_replaces_implementation_pill_in_orchestrator() {
        let mut app = crate::tests::fixture();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.commands[0].state = CommandState::Pending;
        s.commands[0].agent_progress = None;
        s.tickets[0].status = TicketState::DispatchPreparing;
        s.runners[0].opencode = OpenCodeStatus::Unavailable;
        let tile = card(s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Routing);
        assert_eq!(tile.color(s), BLUE);

        app.set_page(Page::Overview);
        let output = frame(&mut app, egui::vec2(1800.0, 1000.0), vec![]);
        let mut text = Vec::new();
        for shape in &output.shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|text| text == TicketState::DispatchPreparing.label_de()));
        assert!(!text.iter().any(|text| text == crate::tr!("Implementieren")));

        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.runners[0].opencode = OpenCodeStatus::Ready { version: "test".into() };
        assert_eq!(card(s, &s.tickets[0]).status_label(s), TicketState::DispatchPreparing.label_de());
        s.runners[0].opencode = OpenCodeStatus::Unavailable;
        s.runners[0].connection = ConnectionState::Unreachable;
        assert_eq!(card(s, &s.tickets[0]).status_label(s), crate::tr!("Wartet auf Runner"));
        assert!(!card(s, &s.tickets[0]).working);
        assert_eq!(card(s, &s.tickets[0]).stage, Stage::Routing);
    }

    #[test]
    fn opencode_initialization_uses_the_linked_orchestrator_run() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.questions.clear();
        s.tickets[0].status = TicketState::Ready;
        s.tickets[0].execution_command = None;
        s.streams[0].ticket_ids.clear();
        s.intent_routing_commands.insert(s.tickets[0].id, s.commands[0].id);
        s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
        let progress = s.commands[0].agent_progress.as_mut().unwrap();
        progress.phase = AgentPhase::Unknown;
        progress.summary = "Supported OpenCode service unavailable; no external write attempted".into();
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Routing);
        assert_eq!(tile.status_label(&s), TicketState::Ready.label_de());

        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        s.runners[0].opencode = OpenCodeStatus::Unavailable;
        s.tickets[0].status = TicketState::Dispatching;
        assert_eq!(card(&s, &s.tickets[0]).status_label(&s), TicketState::Dispatching.label_de());
    }

    #[test]
    fn session_wait_is_yellow_in_intent_details_and_overview() {
        let mut app = crate::tests::fixture();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.commands.clear();
        s.questions.clear();
        let ticket = &mut s.tickets[0];
        ticket.status = TicketState::WaitingSession;
        ticket.execution_command = None;
        ticket.routing_note = "Wartet auf erfolgreichen Abschluss der ausgewählten Session".into();
        let id = ticket.id;

        let label = TicketState::WaitingSession.label_de();
        let size = egui::vec2(1800.0, 1000.0);
        for (page, fill) in [(Page::Tasks, design::pill_fill(AMBER)),
            (Page::Overview, design::pill_fill(AMBER))] {
            app.set_page(page);
            if page == Page::Tasks {
                app.detail = Some(id);
            }
            let output = frame(&mut app, size, vec![]);
            let mut text = Vec::new();
            for shape in &output.shapes {
                crate::tests::shape_text(&shape.shape, &mut text);
            }
            assert!(text.iter().any(|text| text == label), "{page:?}");
            assert!(output.shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Rect(rect) => rect.fill == fill,
                _ => false,
            }), "{page:?} must render the expected status pill color");
        }
    }

    #[test]
    fn background_execution_does_not_light_up_routing() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        let project = Some(s.tickets[0].project_id);
        s.questions.clear();
        s.tickets.clear();
        s.streams[0].ticket_ids.clear();
        let command = &mut s.commands[0];
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        assert!(!orchestration_active(&s, project));

        s.commands[0].agent_spec.as_mut().unwrap().role = "supervisor".into();
        assert!(!orchestration_active(&s, project));
        s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
        assert!(orchestration_active(&s, project));

        s.commands[0].kind = CommandKind::PrepareWorkspace;
        s.commands[0].agent_progress = None;
        s.streams[0].goal = "Orchestrator".into();
        assert!(orchestration_active(&s, project));
    }

    #[test]
    fn status_gear_follows_agent_activity_across_execution_and_validation() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        s.questions.clear();
        for phase in [AgentPhase::Starting, AgentPhase::Running, AgentPhase::Finalizing] {
            s.commands[0].agent_progress.as_mut().unwrap().phase = phase;
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.starting_execution(), phase == AgentPhase::Starting);
            assert_eq!(tile.color(&s), BLUE);
            assert_eq!(tile.status_gear_angle(true, 300), Some(std::f32::consts::FRAC_PI_4));
            assert_eq!(tile.status_gear_angle(false, 300), Some(0.0));
        }
        for (phase,state) in [(AgentPhase::WaitingInput,TicketState::ImplementationNeedsReply),
            (AgentPhase::Unknown,TicketState::ImplementationWaitingRunner),
            (AgentPhase::Succeeded,TicketState::WaitingAcceptance)] {
            s.commands[0].agent_progress.as_mut().unwrap().phase = phase;
            s.tickets[0].status = state;
            assert_eq!(card(&s, &s.tickets[0]).status_gear_angle(true, 300), None);
        }

        s.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
        s.tickets[0].status = TicketState::IntegrationRetry;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Validation);
        assert_eq!(tile.status_gear_angle(true, 300), Some(std::f32::consts::FRAC_PI_4));
    }

    #[test]
    fn untitled_submitted_intent_animates_only_when_the_factory_starts_work() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.commands.clear();
        s.tickets[0].execution_command = None;
        s.tickets[0].prompt = Some("Test prompt".into());
        for state in [TicketState::DispatchPreparing, TicketState::Dispatching] {
            s.tickets[0].status = state;
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.status(&s), crate::tr!("Analysiere Intent"));
            assert!(tile.active && tile.working);
            assert_eq!(tile.status_gear_angle(true, 300), Some(std::f32::consts::FRAC_PI_4));
            assert_ne!(tile.status_gear_angle(true, 600), tile.status_gear_angle(true, 300));
        }
        for state in [TicketState::Backlog, TicketState::Ready, TicketState::Draft, TicketState::WaitingRunner, TicketState::DispatchBlocked] {
            s.tickets[0].status = state;
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.status(&s), crate::model::task_status(&s, &s.tickets[0]));
            assert_eq!(tile.status_gear_angle(true, 300), None);
        }
        s.tickets[0].status = TicketState::Backlog;
        s.tickets[0].intent_title = Some("Generated title".into());
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), crate::model::task_status(&s, &s.tickets[0]));
        assert_eq!(tile.status_gear_angle(true, 300), None);
    }

    #[test]
    fn canonical_wait_does_not_inherit_active_work_from_an_old_command() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.questions.clear();
        s.commands[0].state = CommandState::Accepted;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        for &state in TicketState::ALL.iter().filter(|state| state.pill_status() == "technical") {
            s.tickets[0].status = state;
            s.tickets[0].state_changed_unix_ms = now_ms();
            let tile = card(&s, &s.tickets[0]);
            assert!(!tile.working && !tile.active, "{state:?}");
            assert_eq!(tile.color(&s), BLUE, "{state:?}");
            assert_eq!(tile.status_gear_angle(true, 300), None);
            assert!(!state.milestone_working(), "{state:?}");
        }
    }

    #[test]
    fn queued_intents_are_yellow_and_active_orchestration_gets_a_gear() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.questions.clear();
        s.streams[0].ticket_ids.clear();
        s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        s.tickets[0].execution_command = None;
        s.tickets[0].status = TicketState::Ready;
        for (note, status) in [
            ("Session wartet auf freien Platz", TicketState::WaitingSession),
            ("Wartet auf verfügbaren Runner", TicketState::WaitingRunner),
            ("Wartet auf laufenden Orchestrator", TicketState::Backlog),
        ] {
            s.tickets[0].routing_note = note.into();
            s.tickets[0].status = status;
            let tile = card(&s, &s.tickets[0]);
            assert_eq!(tile.status(&s), status.label_de());
            assert_eq!(tile.color(&s), crate::views::intent_pill_color(status));
            assert!(tile.status_gear_angle(true, 300).is_none());
        }
        s.tickets[0].routing_note = "Orchestrator entscheidet ueber die Session".into();
        s.tickets[0].status = TicketState::Dispatching;
        s.intent_routing_commands.insert(s.tickets[0].id, s.commands[0].id);
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), crate::tr!("Analysiere Intent"));
        assert!(tile.status_gear_angle(true, 300).is_some());
        s.commands[0].state = CommandState::Pending;
        s.tickets[0].status = TicketState::DispatchWaiting;
        assert!(card(&s, &s.tickets[0]).status_gear_angle(true, 300).is_none());
    }

    #[test]
    fn errors_and_unanswered_work_stay_in_overview() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        let mut state = FlowState::default();
        state.observe("test", &s, true, 100_000);
        s.commands[0].state = CommandState::Failed;
        s.tickets[0].status = TicketState::HandoffBlocked;
        state.observe("test", &s, true, 222_000);
        state.observe("test", &s, true, 999_000);
        assert_eq!(flow_cards(&s, None).count(), 1);
        assert!(card(&s, &s.tickets[0]).failure.is_some());
        complete(&mut s);
        let mut question = crate::tests::fixture().snapshot.unwrap().questions[0].clone();
        question.command_id = s.commands[0].id;
        s.questions.push(question);
        s.tickets[0].status = TicketState::ImplementationNeedsReply;
        state.observe("test", &s, true, 1_000_000);
        assert_eq!(flow_cards(&s, None).count(), 1);
        assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Execution);
    }

    #[test]
    fn old_archive_stays_hidden_and_only_motion_freezes_offline() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        let mut state = FlowState::default();
        complete(&mut s);
        state.observe("test", &s, true, 300_000);
        assert_eq!(flow_cards(&s, None).count(), 0);
        s.commands[0].state = CommandState::Accepted;
        s.tickets[0].status = TicketState::InProgress;
        state.observe("test", &s, true, 301_000);
        complete(&mut s);
        s.tickets[0].state_changed_unix_ms = 302_000;
        state.observe("test", &s, true, 302_000);
        let id = s.tickets[0].id;
        assert_eq!(state.position(id, Stage::Routing, Vec2::ZERO, false), Vec2::ZERO);
        state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false);
        state.observe("test", &s, true, 302_200);
        let position = state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false);
        assert!(position.x > 0.0 && position.x < 100.0);
        state.observe("test", &s, false, 400_000);
        state.observe("test", &s, false, 900_000);
        assert_eq!(state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false), position);
        assert_eq!(flow_cards(&s, None).count(), 0);
        state.motion = false;
        assert_eq!(
            state.position(id, Stage::Result, egui::vec2(400.0, 20.0), false),
            egui::vec2(400.0, 20.0)
        );
    }

    #[test]
    fn cancelled_intents_disappear_from_the_flow_and_remain_in_the_archive() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let state = FlowState::default();
        s.commands.clear();
        s.tickets[0].status = TicketState::Backlog;
        assert_eq!(lanes(&s, &state, None)[0].cards[0].ticket.id, s.tickets[0].id);
        s.tickets[0].draft = true;
        s.tickets[0].status = TicketState::Draft;
        assert!(
            lanes(&s, &state, None).iter().all(|lane| lane.cards.is_empty()),
            "Drafts must stay outside the Overview flow"
        );
        s.tickets[0].draft = false;
        s.tickets[0].status = TicketState::Cancelled;
        assert!(lanes(&s, &state, None).iter().all(|lane| lane.cards.is_empty()));
        assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
        assert_eq!(crate::model::task_status(&s, &s.tickets[0]), crate::tr!("Abgebrochen"));
    }

    #[test]
    fn project_filter_and_runner_stacks_prioritize_waiting_work() {
        let app = crate::tests::fixture();
        let mut s = (*app.snapshot.unwrap()).clone();
        let first = s.tickets[0].project_id;
        s.tickets[0].status = TicketState::ImplementationNeedsReply;
        let second = ProjectId::new();
        for index in 0..7 {
            let mut t = s.tickets[0].clone();
            t.id = TicketId::new();
            t.project_id = if index == 6 { second } else { first };
            t.execution_command = None;
            t.status = TicketState::InProgress;
            t.priority = 3;
            // Share the actual stream, except the task from another project.
            if index != 6 {
                s.streams[0].ticket_ids.push(t.id);
            }
            s.tickets.push(t);
        }
        let state = FlowState::default();
        let global = lanes(&s, &state, None);
        let scoped = lanes(&s, &state, Some(first));
        assert_eq!(global.iter().map(|l| l.cards.len()).sum::<usize>(), 8);
        assert_eq!(scoped.iter().map(|l| l.cards.len()).sum::<usize>(), 7);
        let executing = scoped.iter().find(|l| l.key == "implementation").unwrap();
        assert_eq!(executing.cards.len(), 7);
        assert!(executing.cards[0].waiting);
        assert_eq!(executing.key, "implementation");
        assert_eq!(executing.title, "Implementer");
        let other = lanes(&s, &state, Some(second));
        assert_eq!(other.iter().map(|l| l.cards.len()).sum::<usize>(), 1);
    }

    fn frame(app: &mut App, size: Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
        let ctx = app.backend.context().clone();
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    }

    #[test]
    fn overview_phase_change_moves_the_card_and_reflows_both_lanes_together() {
        use factory_protocol::desktop_reads::{ViewQuery, SCROLL_CAPABILITY};
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        let project = app.settings.project;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(SCROLL_CAPABILITY.into());
        snapshot.commands.clear();
        snapshot.questions.clear();
        let moving = &mut snapshot.tickets[0];
        moving.status = TicketState::Backlog;
        moving.execution_command = None;
        let moving_id = moving.id;
        let mut source = moving.clone();
        source.id = TicketId::new();
        source.priority -= 1;
        let source_id = source.id;
        let mut destination = source.clone();
        destination.id = TicketId::new();
        destination.status = TicketState::Validating;
        let destination_id = destination.id;
        snapshot.tickets.extend([source, destination]);
        app.desktop_window = Some((ViewQuery { view: "overview".into(), project,
            navigation_project: project, overview_project: project, ..Default::default() },
            None, None, vec![], None));

        let size = egui::vec2(1800.0, 1000.0);
        let ctx = app.backend.context().clone();
        let card_rect = |id| -> Rect {
            ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap()
        };
        frame(&mut app, size, vec![]);
        let before = [moving_id, source_id, destination_id].map(card_rect);

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Validating;
        app.factory_flow.last_wall = Some(u64::MAX);
        frame(&mut app, size, vec![]);
        assert_eq!([moving_id, source_id, destination_id].map(card_rect).map(|r| r.min), before.map(|r| r.min));

        app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
        app.factory_flow.last_wall = Some(u64::MAX);
        frame(&mut app, size, vec![]);
        let halfway = [moving_id, source_id, destination_id].map(card_rect);

        app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
        app.factory_flow.last_wall = Some(u64::MAX);
        frame(&mut app, size, vec![]);
        let after = [moving_id, source_id, destination_id].map(card_rect);
        assert_eq!(after[0].left(), before[2].left());
        assert!(after[1].top() < before[1].top());
        assert!(after[2].top() > before[2].top());
        for i in 0..3 {
            assert!(halfway[i].min.distance(before[i].min.lerp(after[i].min, 0.5)) < 0.1);
        }
    }

    #[test]
    fn overview_cards_are_in_place_on_reflow_and_on_return() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        snapshot.questions.clear();
        let ticket = &mut snapshot.tickets[0];
        ticket.status = TicketState::Backlog;
        ticket.execution_command = None;
        let id = ticket.id;
        let mut preceding = ticket.clone();
        preceding.id = TicketId::new();
        preceding.priority += 1;

        let size = egui::vec2(1800.0, 1000.0);
        let ctx = app.backend.context().clone();
        let card_rect = |id| -> Rect {
            ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap()
        };
        frame(&mut app, size, vec![]);
        let first = card_rect(id);

        let preceding_id = preceding.id;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets.push(preceding);
        frame(&mut app, size, vec![]);
        let second = card_rect(id);
        assert!(second.top() > first.top());
        assert!((second.top() - card_rect(preceding_id).bottom() - design::FLOW_CARD_GAP).abs() < 0.1);

        app.settings.page = Page::Tasks;
        frame(&mut app, size, vec![]);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Validating;
        app.settings.page = Page::Overview;
        frame(&mut app, size, vec![]);
        let validation: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-lane", "validation")))).unwrap();
        let returned = card_rect(id);
        assert!((returned.left() - validation.left()).abs() < 0.1);
        assert!((returned.top() - validation.top() - 74.0).abs() < 0.1);
    }

    #[test]
    fn acceptance_card_opens_the_indexed_session_without_accepting() {
        use factory_protocol::desktop_reads::{self, IntentContext, IntentIntegration, IntentIntegrationEvent, IntentIntegrationStep, IntentRow};
        use factory_protocol::project_sync::{IntegrationStatus, MergerIntegrationProgress};

        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.push(desktop_reads::CAPABILITY.into());
        s.server_capabilities.push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
        s.tickets[0].status = TicketState::WaitingAcceptance;
        s.questions.clear();
        let intent = IntentRow::from_ticket(&s.tickets[0]);
        let id = intent.id;
        let mut commands = std::mem::take(&mut s.commands);
        let root = commands[0].session_root();
        commands[0].state = CommandState::Succeeded;
        let streams = std::mem::take(&mut s.streams);

        let size = egui::vec2(1360.0, 900.0);
        for _ in 0..3 { frame(&mut app, size, vec![]); }
        let card: Rect = app.backend.context().data(|d|
            d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap();
        click(&mut app, size, card);
        assert!(app.tabs.is_empty(), "the compact card has not loaded its details yet");

        app.backend.emit_for_test(crate::backend::Event::IntentContext(id, Ok(IntentContext {
            intent, commands, streams, questions: vec![], next_before: None,
            problem: None, runner_offline: false, review_outcomes: Default::default(),
            integration: Some(IntentIntegration {
                timeline: None,
                progress: MergerIntegrationProgress {
                    integration: 1, status: IntegrationStatus::Integrated, commit: None,
                    validation_state: None, branch: Some("main".into()), target_confirmed: true,
                    working: false, blocker: None, delivery_reason: None,
                },
                steps: vec![IntentIntegrationStep {
                    at_ms: 1_786_000_000_000,
                    log: None, validation_log_run: None, git_log_sequence: None,
                    event: IntentIntegrationEvent::Integrated { commit: "a".repeat(40) },
                }],
            }),
        })));
        app.receive();
        assert_eq!(app.active_tab, 1);
        let tab = &app.tabs[0];
        assert_eq!(tab.intent, Some(id));
        assert_eq!(tab.root, root);
        assert_eq!(app.intent_integrations[&id].steps[0].at_ms, 1_786_000_000_000);
        assert!(app.settings.pending.is_empty(), "opening the card does not accept the Intent");
    }

    #[test]
    fn optimistic_close_reflows_immediately_and_reverses_with_a_visible_error() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
        snapshot.commands.clear();
        snapshot.questions.clear();
        snapshot.tickets[0].status = TicketState::WaitingAcceptance;
        snapshot.tickets[0].created_unix_ms = 2;
        let id = snapshot.tickets[0].id;
        let mut next = snapshot.tickets[0].clone();
        next.id = TicketId::new();
        next.created_unix_ms -= 1;
        let next_id = next.id;
        snapshot.tickets.push(next);
        let size = egui::vec2(1800.0, 1000.0);
        let ctx = app.backend.context().clone();
        let rect = |id| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
        let scroll = || ctx.data(|d| d.get_temp::<(Vec2, Vec2)>(egui::Id::new("test-flow-scroll-size"))).unwrap();
        for _ in 0..2 { frame(&mut app, size, vec![]); }
        let before = rect(id);
        let neighbor = rect(next_id);
        let original_scroll = scroll();
        let button = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-intent-accept", id)))).unwrap();
        click(&mut app, size, button);
        assert!(app.factory_flow.hidden.contains(&id), "click must hide before a response arrives");
        let request = app.settings.pending[0].id;
        app.factory_flow.last_wall = Some(u64::MAX);
        frame(&mut app, size, vec![]);
        assert!(!app.factory_flow.visible.contains_key(&id));
        app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
        app.factory_flow.dismissal_clock += design::FLOW_TRANSITION_MS as u64 / 2;
        app.factory_flow.last_wall = Some(u64::MAX);
        frame(&mut app, size, vec![]);
        let departing = rect(id);
        assert!(departing.left() > before.left());
        assert!(rect(next_id).top() < neighbor.top());
        assert!(rect(next_id).top() > before.top());
        assert_eq!(scroll().0.x, original_scroll.0.x, "animation cannot widen scroll content");
        assert_eq!(scroll().1.x, original_scroll.1.x, "animation cannot add a vertical scrollbar");
        app.backend.emit_for_test(crate::backend::Event::Request(request, Err(crate::backend::Failure {
            message: "Acceptance rejected by server".into(), uncertain: false,
        })));
        app.receive();
        app.factory_flow.last_wall = Some(u64::MAX);
        let output = frame(&mut app, size, vec![]);
        assert!(!app.factory_flow.hidden.contains(&id));
        assert!((rect(id).left() - departing.left()).abs() < 0.1, "reverse from the current position");
        let mut texts = Vec::new();
        for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut texts); }
        assert!(texts.iter().any(|text| text.contains("Acceptance rejected by server")));
        app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64;
        app.factory_flow.dismissal_clock += design::FLOW_TRANSITION_MS as u64;
        app.factory_flow.last_wall = Some(u64::MAX);
        frame(&mut app, size, vec![]);
        assert_eq!(rect(id).left(), before.left());
        assert!(app.factory_flow.close_errors.contains_key(&id));
    }

    #[test]
    fn failed_close_returns_even_offline_and_repeated_delivery_errors_do_not_restart_it() {
        let snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let id = snapshot.tickets[0].id;
        let mut state = FlowState::default();
        state.observe("factory", &snapshot, true, 100);
        state.position(id, Stage::Result, Vec2::ZERO, false);
        state.dismissal_lanes[Stage::Result as usize] = true;
        state.position(id, Stage::Result, egui::vec2(0.0, 100.0), true);
        state.accept_started(id, 17);
        state.accept_result(17, Some("Connection failed"), true);
        let (since, _) = state.returning[&id];
        state.observe("factory", &snapshot, false, 100 + design::FLOW_TRANSITION_MS as u64);
        assert_eq!(state.progress(since), 1.0, "offline restoration must complete");
        assert_eq!(state.clock, 0, "agent animation still freezes offline");
        assert_eq!(state.position(id, Stage::Result, egui::vec2(0.0, 100.0), false),
            egui::vec2(0.0, 100.0), "neighbor reflow must also finish offline");
        state.accept_result(17, Some("Still offline"), true);
        assert_eq!(state.returning[&id].0, since);
        assert_eq!(state.close_errors[&id], "Still offline");
        state.accept_result(17, None, false);
        assert!(state.hidden.contains(&id));
        assert!(!state.close_errors.contains_key(&id));
    }

    #[test]
    fn successful_close_stays_hidden_until_the_snapshot_catches_up() {
        let snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let id = snapshot.tickets[0].id;
        let mut state = FlowState::default();
        state.accept_started(id, 17);
        state.accept_result(17, None, false);
        for _ in 0..3 {
            assert!(lanes(&snapshot, &state, None).iter().all(|lane|
                lane.cards.iter().all(|card| card.ticket.id != id)));
        }
        assert!(!state.accept_requests.contains_key(&17));
        assert!(state.close_errors.is_empty());
    }

    #[test]
    fn externally_removed_card_keeps_an_exit_visual_and_reflows_its_lane() {
        let mut snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
        snapshot.tickets[0].status = TicketState::WaitingAcceptance;
        let ticket = snapshot.tickets[0].clone();
        let mut state = FlowState::default();
        state.changed_lanes(&lanes(&snapshot, &state, None));
        state.visible.insert(ticket.id, DepartingCard {
            ticket: ticket.clone(), position: egui::vec2(800.0, 100.0),
            size: design::FLOW_CARD_SIZE, since: 0,
            activity: None,
        });
        snapshot.tickets.clear();
        state.reconcile_cards(&BTreeSet::new());
        assert!(state.departures.contains_key(&ticket.id));
        assert!(state.changed_lanes(&lanes(&snapshot, &state, None))[Stage::Result as usize]);
        state.clock = design::FLOW_TRANSITION_MS as u64;
        state.dismissal_clock = design::FLOW_TRANSITION_MS as u64;
        state.reconcile_cards(&BTreeSet::new());
        assert!(state.departures.is_empty());
    }

    #[test]
    fn acceptance_checkmark_submits_once_from_overview_and_list_without_opening_the_intent() {
        for (page, width) in [(Page::Overview, 1360.0), (Page::Tasks, 820.0), (Page::Tasks, 1360.0)] {
            let mut app = crate::tests::fixture();
            app.settings.page = page;
            app.factory_flow.motion = false;
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            s.server_capabilities.push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
            s.tickets[0].status = TicketState::WaitingAcceptance;
            s.tickets[0].key = "YOLO-226".into();
            let title = task_intent_text(&s.tickets[0]);
            let id = s.tickets[0].id;
            let revision = s.tickets[0].revision;
            let size = egui::vec2(width, 900.0);
            for _ in 0..2 { frame(&mut app, size, vec![]); }
            let output = frame(&mut app, size, vec![]);
            let ctx = app.backend.context().clone();
            let button: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-intent-accept", id)))).unwrap();
            let status_fill = design::pill_fill(crate::views::intent_pill_color(TicketState::WaitingAcceptance));
            let pill = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if r.fill == status_fill && r.rect.right() < button.left() => Some(r.rect),
                _ => None,
            }).unwrap();
            assert_eq!(button.width(), design::INTENT_ACCEPT_WIDTH);
            assert!(button.height() > pill.height());
            let card_key = if page == Page::Overview { "test-flow-task" } else { "test-task-card" };
            let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new((card_key, id)))).unwrap();
            assert_eq!(button.left() - card.right(), design::INTENT_ACCEPT_GAP);
            assert_eq!(button.top(), card.top());
            assert_eq!(button.bottom(), card.bottom());
            let check = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::CHECK
                    && button.contains(text.pos) => Some(text),
                _ => None,
            }).unwrap();
            let ink = check.galley.mesh_bounds.translate(check.pos.to_vec2());
            assert!((ink.center().x - button.center().x).abs() < 0.01);
            assert!((ink.center().y - button.center().y).abs() < 0.01);
            assert_eq!(check.fallback_color, Color32::WHITE);
            assert!(check.galley.job.sections.iter().all(|section| section.format.color == Color32::WHITE));
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.rect == button && rect.fill == crate::app::PURPLE)));
            // Cards use a subdued status border; only the action has full intensity.
            let border = crate::app::PURPLE.gamma_multiply(0.8);
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.rect == card && rect.stroke.color == border)));
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if card.contains_rect(rect.rect)
                    && rect.rect.width() == 3.0 && rect.fill == border)));
            if page == Page::Overview {
                let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap();
                assert!(!card.intersects(button));
                assert!(card.contains_rect(pill));
                let title = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == title && card.contains(text.pos) => Some(text.pos),
                    _ => None,
                }).unwrap();
                assert_eq!(title.x, pill.left());
                assert_eq!(title.y - pill.bottom(), 4.0);
            } else {
                let title: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-row-title", id)))).unwrap();
                assert!(title.right() < button.left());
            }
            let hovered = frame(&mut app, size, vec![egui::Event::PointerMoved(button.center())]);
            assert!(hovered.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.rect == button && rect.fill == design::HOVER_FILL)));
            click(&mut app, size, button);
            click(&mut app, size, button);
            assert!(app.tabs.is_empty() && app.detail.is_none());
            let [request] = app.settings.pending.as_slice() else { panic!("expected one acceptance") };
            assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
            let body: factory_protocol::RunIntentAction = serde_json::from_value(request.body.clone()).unwrap();
            assert_eq!(body.action, factory_protocol::IntentAction::Accept);
            assert_eq!(body.expected_revision, revision);
        }
    }

    #[test]
    fn overview_sidebar_replaces_clock_when_only_acceptance_cards_remain() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        complete(s);
        s.tickets[0].status = TicketState::TargetMainConfirmed;
        s.tickets[0].state_changed_unix_ms = now_ms();
        let mut other = s.tickets[0].clone();
        other.id = TicketId::new();
        other.execution_command = None;
        other.status = TicketState::Accepted;
        s.tickets.push(other);

        fn sidebar_icons(app: &mut App) -> Vec<String> {
            let output = frame(app, egui::vec2(1360.0, 900.0), vec![]);
            let row = app.backend.context().data(|d| {
                d.get_temp::<Rect>(egui::Id::new(("test-project-navigation", Page::Overview)))
                    .unwrap()
            });
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if row.contains(t.pos) => Some(t.galley.job.text.clone()),
                _ => None,
            }).collect()
        }

        let text = sidebar_icons(&mut app);
        assert!(text.iter().any(|s| s == design::ACCEPTANCE_ICON), "{text:?}");
        assert!(!text.iter().any(|s| s == icons::QUESTION));

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::WaitingAcceptance;
        let text = sidebar_icons(&mut app);
        assert!(text.iter().any(|s| s == design::ACCEPTANCE_ICON), "{text:?}");
        assert!(!text.iter().any(|s| s == icons::CLOCK));

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::ImplementationNeedsReply;
        let text = sidebar_icons(&mut app);
        assert!(text.iter().any(|s| s == icons::QUESTION), "{text:?}");
        assert!(!text.iter().any(|s| s == design::ACCEPTANCE_ICON));

        // After the last card is accepted, neither badge remains.
        for ticket in &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets {
            ticket.status = TicketState::Accepted;
        }
        let s = app.snapshot.as_ref().unwrap();
        assert_eq!(factory_attention(s, &app.factory_flow, app.settings.project), None);
    }

    #[test]
    fn overview_sidebar_and_cards_follow_the_selected_project() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        app.settings.hide_overview_session_activity = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.tickets[0].routing_note = factory_protocol::DISCUSSION_OPEN_NOTE.into();
        s.tickets[0].status = TicketState::DiscussionNeedsDecision;
        let discussion = s.commands[0].agent_spec.as_mut().unwrap();
        discussion.discussion = true;
        discussion.read_only = true;
        s.commands[0].state = CommandState::Succeeded;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;

        let mut project = s.projects[0].clone();
        project.id = ProjectId::new();
        s.projects.push(project.clone());
        let mut running = s.tickets[0].clone();
        running.id = TicketId::new();
        running.project_id = project.id;
        running.routing_note.clear();
        running.status = TicketState::InProgress;
        let mut stream = s.streams[0].clone();
        stream.id = StreamId::new();
        stream.project_id = project.id;
        stream.ticket_ids = vec![running.id];
        let mut run = s.commands[0].clone();
        run.id = CommandId::new();
        run.stream_id = stream.id;
        run.state = CommandState::Accepted;
        run.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let spec = run.agent_spec.as_mut().unwrap();
        spec.discussion = false;
        spec.read_only = false;
        running.execution_command = Some(run.id);
        s.tickets.push(running.clone());
        s.streams.push(stream);
        s.commands.push(run.clone());

        // This Inbox blocker is from a project that has no cards on the board.
        project.id = ProjectId::new();
        project.deleted = true;
        let mut inbox_only = running.clone();
        inbox_only.id = TicketId::new();
        inbox_only.project_id = project.id;
        inbox_only.status = TicketState::HandoffBlocked;
        s.intent_problems.push(factory_protocol::IntentProblem {
            ticket_id: inbox_only.id,
            command_id: run.id,
            reason: "Blocked".into(),
            solution: None,
            mcp: None,
        });
        s.tickets.push(inbox_only);
        assert!(crate::model::active_intent_problems(s, project.id).next().is_some());
        s.projects.push(project);
        let preview = "Factory · Fehlgeschlagen";
        let size = egui::vec2(1680.0, 900.0);
        let ctx = app.backend.context().clone();
        let row = || ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-project-navigation", Page::Overview))).unwrap());
        let has_icon = |output: &egui::FullOutput, icon: &str, color| {
            output.shapes.iter().any(|entry| matches!(&entry.shape,
                egui::Shape::Text(t) if row().contains(t.pos) && t.galley.job.text == icon && t.galley.job.sections[0].format.color == color))
        };
        let selected = app.settings.project;
        let output = frame(&mut app, size, vec![]);
        assert!(has_icon(&output, icons::QUESTION, crate::app::PURPLE));
        assert!(ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", running.id)))).is_none());
        app.set_project(Some(running.project_id));
        // Let the shell observe the initial snapshot before populating the preview cache.
        let _ = frame(&mut app, size, vec![]);
        app.factory_flow.activity.entry(run.id).or_default().lines = vec![
            LayoutJob::simple(preview.into(), activity_font(), Color32::LIGHT_GRAY, f32::INFINITY).into()];
        let output = frame(&mut app, size, vec![]);
        assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
            egui::Shape::Text(t) if t.galley.job.text == preview)));
        assert!(has_icon(&output, icons::GEAR_SIX, BLUE));

        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.commands[1].state = CommandState::Failed;
        s.tickets.iter_mut().find(|t| t.id == running.id).unwrap().status = TicketState::HandoffBlocked;
        let output = frame(&mut app, size, vec![]);
        assert!(has_icon(&output, icons::WARNING_CIRCLE, RED));
        let failed_card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", running.id)))).unwrap();
        assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
            egui::Shape::Text(t) if failed_card.contains(t.pos) && t.galley.job.text == TicketState::HandoffBlocked.label_de())));
        assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
            egui::Shape::Rect(r) if failed_card.contains_rect(r.rect) && r.fill == design::pill_fill(RED))));

        app.set_project(selected);
        assert!(has_icon(&frame(&mut app, size, vec![]), icons::QUESTION, crate::app::PURPLE));
    }

    #[test]
    fn overview_acceptance_keeps_order_when_a_result_leaves() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let mut result = s.tickets[0].clone();
        result.status = TicketState::WaitingAcceptance;
        result.created_unix_ms = 20;
        let mut same_time = result.clone();
        same_time.id = TicketId::new();
        let (first, second) = if result.id > same_time.id { (result, same_time) } else { (same_time, result) };
        let mut third = second.clone();
        third.id = TicketId::new();
        third.created_unix_ms = 10;
        third.priority = u8::MAX;
        let state = FlowState::default();
        let order = |s: &Snapshot| lanes(s, &state, None)[Stage::Result as usize].cards.iter()
            .map(|card| card.ticket.id).collect::<Vec<_>>();

        s.tickets = vec![second.clone(), first.clone(), third.clone()];
        assert_eq!(order(&s), [first.id, second.id, third.id]);

        // The accepted result leaves; the older result's priority does not move it up.
        s.tickets[1].status = TicketState::Accepted;
        assert_eq!(order(&s), [second.id, third.id]);
    }

    #[test]
    fn overview_loading_shell_stays_still_without_scrollbars() {
        use egui::emath::GuiRounding;
        for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
            let mut app = crate::tests::fixture();
            app.settings.page = Page::Overview;
            app.connecting = true;
            app.online = false;
            app.error = None;
            let ctx = app.backend.context().clone();
            let mut previous = None;
            for index in 0..8 {
                // Exercise both initial connection and reconnecting with old data.
                if index == 4 { app.snapshot = None; }
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(973.3, 617.7))),
                    events: vec![egui::Event::PointerMoved(egui::pos2(950.0, 590.0))],
                    time: Some(index as f64 * 0.04),
                    ..Default::default()
                };
                input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                    .native_pixels_per_point = Some(pixels_per_point);
                let output = ctx.run(input, |ctx| app.draw_shell(ctx));
                assert!(crate::skeleton::tests::overview_visible(&output));
                let viewport = output.shapes.iter().find_map(|entry| match &entry.shape {
                    egui::Shape::Rect(rect) if rect.rect.height() == 54.0
                        && rect.fill == design::FLOW_HEADER_FILL => Some(entry.clip_rect),
                    _ => None,
                }).unwrap();
                let mut geometry = Vec::new();
                for entry in &output.shapes {
                    let egui::Shape::Rect(rect) = &entry.shape else { continue };
                    if !rect.rect.intersect(entry.clip_rect).intersect(viewport).is_positive()
                        || rect.rect.contains_rect(viewport) { continue; }
                    let fill = rect.fill;
                    assert!(fill == design::FLOW_HEADER_FILL
                        || fill == Color32::from_rgb(27, 31, 39)
                        || ((43..=53).contains(&fill.r())
                            && fill.g() == fill.r() + 5 && fill.b() == fill.r() + 12),
                        "unexpected non-placeholder rectangle in loading viewport: {rect:?}");
                    // Header font metrics can settle on the first scaled frame.
                    // The placeholders must stay fixed within the content viewport.
                    geometry.push(rect.rect.translate(-viewport.min.to_vec2())
                        .round_to_pixels(pixels_per_point));
                }
                if let Some(previous) = &previous {
                    assert_eq!(&geometry, previous, "loading shell must not shift between frames");
                }
                previous = Some(geometry);
            }
        }
    }

    #[test]
    fn overview_loads_until_the_requested_project_arrives_even_when_empty() {
        use factory_protocol::desktop_reads::{ViewQuery, SCROLL_CAPABILITY};
        crate::i18n::set_language(crate::i18n::Language::German);
        let mut app = crate::tests::fixture();
        let mut snapshot = app.snapshot.as_deref().unwrap().clone();
        snapshot.server_capabilities.push(SCROLL_CAPABILITY.into());
        let other = ProjectId::new();
        let mut other_project = snapshot.projects[0].clone();
        other_project.id = other;
        snapshot.projects.push(other_project);
        app.snapshot = Some(Arc::new(snapshot.clone()));
        let project = app.settings.project;
        let query = ViewQuery { view: "overview".into(), project, navigation_project: project,
            overview_project: project, ..Default::default() };
        let size = egui::vec2(1680.0, 900.0);
        let rendered = |app: &mut App, label: &str| {
            let output = frame(app, size, vec![]);
            if label == crate::tr!("Wird geladen …") {
                return crate::skeleton::tests::overview_visible(&output);
            }
            let mut text = vec![];
            for entry in &output.shapes { crate::tests::shape_text(&entry.shape, &mut text); }
            text.iter().any(|text| text == label)
        };
        let loading = crate::tr!("Wird geladen …");
        let title = crate::tr!("Warten auf Abnahme");
        let empty_lane = format!("{title} (0)");

        frame(&mut app, size, vec![]); // Request Intents for this same project.
        let publish = |app: &mut App, query: ViewQuery, empty| {
            let mut page = crate::scroll_window::tests::page(&snapshot, 100);
            if query.view == "overview" {
                page.next = None;
                page.previous = None;
            }
            if empty {
                page.rows.clear();
            }
            for row in &mut page.rows {
                row.project_id = query.project.unwrap();
                row.status = TicketState::WaitingAcceptance;
            }
            page.snapshot.tickets = page.rows.iter().map(|row| row.list_ticket()).collect();
            app.backend.emit_for_test(crate::backend::Event::DesktopView(query, page, vec![]));
            app.receive();
        };
        publish(&mut app, ViewQuery { view: "tasks".into(), ..query.clone() }, false);
        app.set_page(Page::Overview);
        assert!(rendered(&mut app, loading));
        assert!(!rendered(&mut app, &empty_lane));

        publish(&mut app, query.clone(), false);
        assert!(!rendered(&mut app, loading));
        assert!(rendered(&mut app, &format!("{title} (25)")));
        app.set_project(Some(other));
        assert!(rendered(&mut app, loading));

        publish(&mut app, ViewQuery { project: Some(other), navigation_project: Some(other),
            overview_project: Some(other), ..query }, true);
        assert!(!rendered(&mut app, loading));
        assert!(rendered(&mut app, &empty_lane));
    }

    #[test]
    fn overview_opens_only_the_selected_lane_stack_without_page_navigation() {
        crate::i18n::set_language(crate::i18n::Language::German);
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let project = app.settings.project.unwrap();
        let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
        snapshot.projects.iter_mut().find(|p| p.id == project).unwrap().max_sessions = 8;
        let template = snapshot.tickets[0].clone();
        snapshot.tickets = (0..20).map(|i| Ticket {
            id: TicketId::new(), project_id: project, status: TicketState::WaitingAcceptance,
            created_unix_ms: i, ..template.clone()
        }).collect();
        let oldest = snapshot.tickets[0].id;
        snapshot.tickets.push(Ticket {
            id: TicketId::new(), project_id: project, status: TicketState::InProgress, ..template
        });
        app.snapshot = Some(snapshot.into());
        let size = egui::vec2(1680.0, 5000.0);
        let text_rect = |output: &egui::FullOutput, text: &str| output.shapes.iter().find_map(|entry| match &entry.shape {
            egui::Shape::Text(t) if t.galley.job.text == text => Some(t.visual_bounding_rect()),
            _ => None,
        });
        let rendered = |app: &App| app.backend.context().data_mut(|d| {
            let id = egui::Id::new(("test-flow-task", oldest));
            let present = d.get_temp::<Rect>(id).is_some();
            d.remove::<Rect>(id);
            present
        });
        let output = frame(&mut app, size, vec![]);
        assert!(text_rect(&output, "Warten auf Abnahme (20)").is_some());
        assert!(rendered(&app));
        assert!(text_rect(&output, "1 weitere Intents").is_none());

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let template = snapshot.tickets[0].clone();
        snapshot.tickets.push(Ticket {
            id: TicketId::new(), created_unix_ms: 20, ..template
        });
        let output = frame(&mut app, size, vec![]);
        assert!(text_rect(&output, "Warten auf Abnahme (21)").is_some());
        assert!(text_rect(&output, "Implementer (1 Intents) · Limit 8").is_some());
        assert!(text_rect(&output, "Nächste Seite").is_none());
        assert!(text_rect(&output, "Erste Seite").is_none());
        assert!(!rendered(&app));
        click(&mut app, size, text_rect(&output, "1 weitere Intents").unwrap());
        let expanded = frame(&mut app, size, vec![]);
        assert!(rendered(&app));
        assert!(text_rect(&expanded, "Weniger anzeigen").is_some());
        assert!(text_rect(&expanded, "Implementer (1 Intents) · Limit 8").is_some());
    }

    #[test]
    fn overview_capacity_header_does_not_count_or_hide_waiting_session_cards() {
        crate::i18n::set_language(crate::i18n::Language::German);
        let mut app=crate::tests::fixture();
        app.settings.page=Page::Overview;
        app.factory_flow.motion=false;
        let project=app.settings.project.unwrap();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let template=snapshot.tickets[0].clone();
        snapshot.tickets=(0..4).map(|i| Ticket {
            id:TicketId::new(),project_id:project,
            status:if i==3 {TicketState::ExecutionWaitingCapacity} else {TicketState::InProgress},
            ..template.clone()
        }).collect();
        snapshot.project_capacity.insert(project,factory_protocol::ProjectCapacity {occupied:3,limit:3,waiting:1});
        let output=frame(&mut app,egui::vec2(1680.0,1400.0),vec![]);
        assert!(output.shapes.iter().any(|entry|matches!(&entry.shape,egui::Shape::Text(t)
            if t.galley.job.text=="Implementer (3/3) · 1 wartend")));
        let snapshot=app.snapshot.as_ref().unwrap();
        let lanes=lanes(snapshot,&app.factory_flow,Some(project));
        assert_eq!(lanes.iter().find(|lane|lane.stage==Stage::Execution).unwrap().cards.len(),4);
        assert_eq!(TicketState::ExecutionWaitingCapacity.pill_status(),"technical");
        assert!(!TicketState::ExecutionWaitingCapacity.requires_attention());
    }

    #[test]
    fn overview_menu_wait_colors_follow_every_intent_timeout() {
        use factory_protocol::desktop_reads::OverviewAttention;
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let since = 1_000_000;
        for &status in TicketState::ALL.iter().filter(|state|
            state.visible_overview_column().is_some() && state.pill_status() == "technical")
        {
            s.tickets[0].status = status;
            s.tickets[0].state_changed_unix_ms = since;
            let deadline = status.wait_yellow_after_ms().map(|limit| since + limit);
            let tile = card(&s, &s.tickets[0]);
            for now in [since - 1, since, deadline.unwrap_or(since + 900_000) - 1,
                deadline.unwrap_or(since + 900_000), u64::MAX]
            {
                let expected = if status.presentation_status(since, now) == "technical" {
                    FactoryAttention::Waiting
                } else { FactoryAttention::WaitingNormal };
                assert_eq!(tile.attention_at(now), expected, "{status:?}/{now}");
                assert_eq!(FactoryAttention::from_indexed(OverviewAttention::Waiting, false, deadline, now),
                    expected, "{status:?}/{now}");
                assert!(matches!(expected.indicator(), design::RowIndicator::Status(icon, color, _)
                    if icon == icons::CLOCK && color == if expected == FactoryAttention::Waiting { AMBER } else { BLUE }));
            }
        }
    }

    #[test]
    fn overview_waiting_uses_a_quiet_yellow_clock_unless_work_or_attention_takes_priority() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let project = Some(s.tickets[0].project_id);
        let flow = FlowState::default();
        s.tickets[0].status = TicketState::WaitingRunner;
        assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Waiting));
        assert!(matches!(FactoryAttention::Waiting.indicator(),
            design::RowIndicator::Status(icon, color, _) if icon == icons::CLOCK && color == AMBER));

        let mut other = s.tickets[0].clone();
        other.id = TicketId::new();
        s.tickets.push(other);
        for (status, expected) in [
            (TicketState::InProgress, FactoryAttention::Working),
            (TicketState::WaitingAcceptance, FactoryAttention::Waiting),
            (TicketState::TargetMainConfirmed, FactoryAttention::Waiting),
            (TicketState::ImplementationNeedsReply, FactoryAttention::Questions),
            (TicketState::HandoffBlocked, FactoryAttention::Blocked),
        ] {
            s.tickets[1].status = status;
            assert_eq!(factory_attention(&s, &flow, project), Some(expected));
        }
        assert!(matches!(FactoryAttention::Working.indicator(),
            design::RowIndicator::Activity(color, _) if color == BLUE));
    }

    #[test]
    fn overview_attention_prefers_work_to_acceptance_but_not_to_questions() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        let project = Some(s.tickets[0].project_id);
        let flow = FlowState::default();
        s.tickets[0].status = TicketState::WaitingAcceptance;
        assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::WaitingAcceptance));

        let mut working = s.tickets[0].clone();
        working.id = TicketId::new();
        working.status = TicketState::InProgress;
        s.tickets.push(working);
        assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Working));

        for status in [TicketState::WaitingRunner, TicketState::RecoveryQueued, TicketState::IntegrationQueued] {
            s.tickets[1].status = status;
            assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Waiting));
        }
        s.tickets[1].status = TicketState::WaitingAcceptance;
        assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::WaitingAcceptance));

        s.tickets[0].status = TicketState::ImplementationNeedsReply;
        assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Questions));
    }

    #[test]
    fn overview_attention_excludes_cards_in_a_collapsed_stack() {
        let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
        s.tickets[0].status = TicketState::ImplementationNeedsReply;
        let mut flow = FlowState::default();
        for _ in 1..design::FLOW_VISIBLE_CARDS {
            let mut question = s.tickets[0].clone();
            question.id = TicketId::new();
            s.tickets.push(question);
        }
        let mut failed = s.tickets[0].clone();
        failed.id = TicketId::new();
        failed.status = TicketState::ExecutionModelMissing;
        failed.routing_note = factory_protocol::DISCUSSION_OPEN_NOTE.into();
        failed.execution_command = None;
        s.tickets.push(failed);
        assert_eq!(factory_attention(&s, &flow, Some(s.tickets[0].project_id)), Some(FactoryAttention::Questions));
        flow.expanded.insert("implementation".into());
        assert_eq!(factory_attention(&s, &flow, Some(s.tickets[0].project_id)), Some(FactoryAttention::Blocked));
    }

    fn click(app: &mut App, size: Vec2, rect: Rect) {
        let pos = rect.center();
        for pressed in [true, false] {
            frame(
                app,
                size,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn overview_scrolls_at_the_edges_with_compact_canvas_insets() {
        for size in [egui::vec2(800.0, 600.0), egui::vec2(1680.0, 900.0)] {
            for right_edge in [false, true] {
                let mut app = crate::tests::fixture();
                app.settings.page = Page::Overview;
                app.factory_flow.motion = false;
                let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
                let mut ticket = snapshot.tickets[0].clone();
                ticket.status = TicketState::WaitingAcceptance;
                snapshot.tickets = (0..8).map(|_| {
                    let mut ticket = ticket.clone();
                    ticket.id = TicketId::new();
                    ticket
                }).collect();
                let ctx = app.backend.context().clone();
                frame(&mut app, size, vec![]);
                let rect = |key| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(key))).unwrap();
                let content = rect("test-page-content");
                let viewport = rect("test-flow-scroll-rect");
                assert_eq!(content.right(), size.x);
                assert_eq!(content.bottom(), size.y);
                assert_eq!(viewport.min, content.min);
                assert!((viewport.right() - content.right()).abs() <= 16.0);
                assert!((viewport.bottom() - content.bottom()).abs() <= 16.0);
                let header = || ctx.data(|d| d.get_temp::<Rect>(
                    egui::Id::new(("test-flow-lane", "routing")))).unwrap();
                let before = header();
                assert_eq!(before.left() - viewport.left(), 12.0);
                assert_eq!(before.top() - viewport.top(), 12.0);
                let pos = egui::pos2(
                    if right_edge { content.right() - 2.0 } else { content.left() + 2.0 },
                    content.center().y,
                );
                frame(&mut app, size, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -300.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
                frame(&mut app, size, vec![]);
                assert!(header().top() < before.top(), "scrolling must work at either page edge");
            }
        }
    }

    #[test]
    fn overview_validation_notice_scrolls_with_the_canvas() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let project = app.settings.project.unwrap();
        app.project_picker.entry(project).or_default().validation_script = Some(false);
        let size = egui::vec2(800.0, 400.0);
        let ctx = app.backend.context().clone();
        frame(&mut app, size, vec![]);
        let link = || ctx.data(|d| d.get_temp::<Rect>(
            egui::Id::new("test-validation-chat-link"))).unwrap();
        let before = link();
        let viewport = ctx.data(|d| d.get_temp::<Rect>(
            egui::Id::new("test-flow-scroll-rect"))).unwrap();
        frame(&mut app, size, vec![
            egui::Event::PointerMoved(viewport.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -100.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        frame(&mut app, size, vec![]);
        assert!(link().top() < before.top(), "the notice must not sit outside the scroll area");
    }

    #[test]
    fn overview_widens_cards_without_stretching_connectors() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let ticket = app.snapshot.as_ref().unwrap().tickets[0].id;
        let ctx = app.backend.context().clone();
        let mut render = |width| {
            frame(&mut app, egui::vec2(width, 900.0), vec![]);
            let (headers, card) = ctx.data(|d| {
                let headers = ["routing", "implementation", "validation", "completed"].map(|key| {
                    d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", key))).unwrap()
                });
                let card = d.get_temp::<Rect>(egui::Id::new(("test-flow-task", ticket))).unwrap();
                (headers, card)
            });
            let column_width = headers[0].width();
            assert!((card.width() - column_width).abs() < 0.01);
            for pair in headers.windows(2) {
                assert!((pair[1].width() - column_width).abs() < 0.01);
                let gap = pair[1].left() - pair[0].right();
                assert!((gap - design::FLOW_COLUMN_GAP).abs() < 0.01);
            }
            column_width
        };

        assert_eq!(render(800.0), design::FLOW_MIN_CARD_WIDTH);
        let medium = render(1340.0);
        let wide = render(2000.0);
        assert!(wide > design::FLOW_CARD_SIZE.x);
        assert!((4.0 * (wide - medium) - (2000.0 - 1340.0)).abs() < 1.0);
    }

    #[test]
    fn overview_reuses_the_intent_tab_when_the_target_session_changes() {
        let mut app = crate::tests::fixture();
        app.factory_flow.motion = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let intent = s.tickets[0].id;
        let first = s.commands[0].id;
        let mut next = s.commands[0].clone();
        next.id = CommandId::new();
        let second = next.id;
        s.commands.push(next);
        let questions = std::mem::take(&mut s.questions);

        let size = egui::vec2(1340.0, 900.0);
        let ctx = app.backend.context().clone();
        let reopen = |app: &mut App| {
            app.set_page(Page::Overview);
            assert_eq!(app.active_tab, 0);
            for _ in 0..3 { frame(app, size, vec![]); }
            let card = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", intent)))).unwrap();
            click(app, size, card);
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(app.active_tab, 1);
            assert_eq!(app.tabs[0].intent, Some(intent));
        };

        reopen(&mut app);
        assert_eq!(app.tabs[0].root, first);
        app.tabs[0].sidebar_visible = true;
        app.tabs[0].initialized.insert(first);

        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.tickets[0].execution_command = Some(second);
        s.intent_routing_commands.insert(intent, second);
        reopen(&mut app);
        assert_eq!(app.tabs[0].root, second);
        assert!(app.tabs[0].sidebar_visible);
        assert!(app.tabs[0].initialized.contains(&first),"Changing phase must preserve already opened history");
        assert!(!app.tabs[0].archive_in_phase(app.snapshot.as_deref(),first),
            "Preserved history must not leak into a different native session");

        // A question can send the card back to an earlier session of the same Intent.
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.tickets[0].execution_command = Some(first);
        s.questions = questions;
        reopen(&mut app);
        assert_eq!(app.tabs[0].root, first);
        assert_eq!(app.tabs[0].selected_execution, None);
    }

    #[test]
    fn overview_uses_one_implementation_lane_and_keeps_intents_clickable() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let size = egui::vec2(1340.0, 1100.0);
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.projects.iter_mut().find(|p| Some(p.id) == app.settings.project).unwrap().max_sessions = 5;
        let ticket = s.tickets[0].id;
        let runner = s.commands[0].runner_id;
        let mut other = s.runners[0].clone();
        other.id = RunnerId::new();
        let other_runner = other.id;
        s.runners.push(other);
        let mut add_execution = |runner_id| {
            let mut t = s.tickets[0].clone();
            t.id = TicketId::new();
            let mut stream = s.streams[0].clone();
            stream.id = StreamId::new();
            stream.runner_id = runner_id;
            stream.ticket_ids = vec![t.id];
            let mut command = s.commands[0].clone();
            command.id = CommandId::new();
            command.stream_id = stream.id;
            command.runner_id = runner_id;
            let progress = command.agent_progress.as_mut().unwrap();
            progress.session_id = agent_session_id(command.id);
            progress.message_id = agent_message_id(command.id);
            progress.phase = AgentPhase::Running;
            t.execution_command = Some(command.id);
            let id = t.id;
            s.tickets.push(t);
            s.streams.push(stream);
            s.commands.push(command);
            id
        };
        let second_ticket = add_execution(runner);
        let third_ticket = add_execution(other_runner);
        s.tickets[0].status = TicketState::ImplementationNeedsReply;
        assert_ne!(s.commands[0].session_root(), s.commands[1].session_root());
        let lanes = lanes(s, &app.factory_flow, None);
        assert_eq!(
            lanes.iter().map(|lane| (lane.title.as_str(), lane.icon)).collect::<Vec<_>>(),
            [
                ("Orchestrator", icons::ROBOT),
                ("Implementer", icons::ROBOT),
                (crate::tr!("Validierung"), icons::SHIELD_CHECK),
                (crate::tr!("Warten auf Abnahme"), icons::CHECK_CIRCLE),
            ]
        );
        let execution: Vec<_> = lanes.iter().filter(|lane| lane.key == "implementation").collect();
        assert_eq!(execution.len(), 1);
        assert_eq!(execution[0].key, "implementation");
        assert!(execution[0].cards[0].waiting);
        assert!(execution[0].cards[1..].iter().all(|card| card.working));
        assert_eq!(
            execution[0].cards.iter().map(|c| c.ticket.id).collect::<BTreeSet<_>>(),
            BTreeSet::from([ticket, second_ticket, third_ticket])
        );
        let filtered = self::lanes(s, &app.factory_flow, Some(ProjectId::new()));
        let filtered_execution = filtered.iter().find(|lane| lane.key == "implementation").unwrap();
        assert!(filtered_execution.cards.is_empty());

        for _ in 0..4 {
            frame(&mut app, size, vec![]);
        }
        let ctx = app.backend.context().clone();
        let output = frame(&mut app, size, vec![]);
        let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        }).collect();
        for label in ["Orchestrator (0)", "Implementer (3 Intents) · Limit 5", "Validierung (0)", "Warten auf Abnahme (0)"] {
            assert!(labels.contains(&label), "Missing {label}: {labels:?}");
        }
        for label in ["Eingang (0)", "Reviewer (0)", "Integrator (0)", "Verteilung", "Ausführung", "Ergebnis", "Test-Runner (2)", "Idle-Runner (0)"] {
            assert!(!labels.contains(&label), "Redundant column heading: {label}");
        }
        for subtitle in [
            "Entwürfe & neue Aufgaben",
            "Orchestrierung & Start",
            "Textprüfung vor dem Ergebnis",
            "Git-Konflikte auflösen",
            "Erfolg bleibt 2 Minuten",
        ] {
            assert!(!labels.contains(&subtitle), "Unexpected header subtitle: {subtitle}");
        }
        let header = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
            "test-flow-lane", "implementation",
        )))).unwrap();
        let card = |id| ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
        let first = card(ticket);
        let second = card(second_ticket);
        assert!(first.width() >= design::FLOW_MIN_CARD_WIDTH - 0.01);
        assert!((first.width() - header.width()).abs() < 0.01);
        assert!((design::FLOW_CARD_SIZE.y - 32.0..=design::FLOW_CARD_SIZE.y).contains(&first.height()));
        assert!((second.width() - first.width()).abs() < 0.01);
        assert_eq!(second.height(), first.height());
        assert_eq!(header.left(), first.left());
        assert_eq!(first.left(), second.left());
        assert!(header.bottom() < first.top() && first.bottom() < second.top());
        let header_text: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if header.contains(text.pos) => Some(text),
            _ => None,
        }).collect();
        assert!(header_text.iter().any(|text| text.galley.job.text == "Implementer (3 Intents) · Limit 5"));
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Circle(circle) if header.shrink(6.0).contains(circle.center))));
        assert!(second.right() < size.x && second.bottom() < size.y);
        click(&mut app, size, header);
        assert!(app.tabs.is_empty(), "A lane heading has no task target");
        click(&mut app, size, second);
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs[app.active_tab - 1].intent, Some(second_ticket));
        app.active_tab = 0;
        let question_root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        click(&mut app, size, first);
        assert!(app.dialog.is_none(), "An open question belongs in the normal OpenCode tab");
        assert_eq!(app.tabs[app.active_tab - 1].root, question_root);
        assert!(app.settings.pending.is_empty());
        assert!(app.in_flight.is_empty());
    }

    #[test]
    fn reviewer_queue_start_and_recovery_keep_their_server_status_and_never_turn_red() {
        let app=crate::tests::fixture();
        let mut s=(*app.snapshot.unwrap()).clone();
        for state in [TicketState::ValidationQueued,TicketState::ValidationStarting,
            TicketState::Validating,TicketState::ValidationRecovering,TicketState::ValidationFinalizing] {
            s.tickets[0].status=state;
            s.tickets[0].routing_note="In Validierung (stale prose)".into();
            let tile=card(&s,&s.tickets[0]);
            assert_eq!(tile.stage,Stage::Validation);
            assert_eq!(tile.status(&s),state.label_de());
            assert_ne!(tile.color(&s),RED);
        }
    }

    #[test]
    fn validation_renders_distinct_review_and_merger_statuses_in_one_column() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        let command = &mut s.commands[0];
        command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        s.tickets[0].status = TicketState::IntegrationQueued;
        let merge_id = s.tickets[0].id;
        let mut review = s.tickets[0].clone();
        review.id = TicketId::new();
        review.execution_command = None;
        review.status = TicketState::Validating;
        let review_id = review.id;
        s.tickets.push(review);

        let output = frame(&mut app, egui::vec2(1340.0, 900.0), vec![]);
        let ctx = app.backend.context().clone();
        let header = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", "validation")))).unwrap();
        for (id, status) in [
            (merge_id, TicketState::IntegrationQueued.label_de()),
            (review_id, TicketState::Validating.label_de()),
        ] {
            let card = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
            assert_eq!(card.left(), header.left());
            assert!((card.width() - header.width()).abs() < 0.01);
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if card.contains(text.pos) && text.galley.job.text == status
            )), "Missing status {status}");
        }
    }

    #[test]
    fn active_header_pulses_between_dark_blues_only_with_motion_enabled() {
        assert_eq!(header_fill(false, true, 1050), design::FLOW_HEADER_FILL);
        assert_eq!(header_fill(true, true, 0), design::FLOW_HEADER_BUSY_LOW);
        assert_eq!(header_fill(true, true, 1050), design::FLOW_HEADER_BUSY_HIGH);
        assert_eq!(header_fill(true, false, 0), header_fill(true, false, 1050));
    }

    #[test]
    fn stack_click_expands_and_collapses_without_mutating_tasks() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        for _ in 0..design::FLOW_VISIBLE_CARDS {
            let mut t = s.tickets[0].clone();
            t.id = TicketId::new();
            s.streams[0].ticket_ids.push(t.id);
            s.tickets.push(t);
        }
        let key = "implementation".to_owned();
        let original = s.tickets.clone();
        let size = egui::vec2(1800.0, 5000.0);
        for _ in 0..4 {
            frame(&mut app, size, vec![]);
        }
        let ctx = app.backend.context().clone();
        let stack = |ctx: &egui::Context| {
            ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-stack", &key))))
                .unwrap()
        };
        click(&mut app, size, stack(&ctx));
        assert!(app.factory_flow.expanded.contains(&key));
        frame(&mut app, size, vec![]);
        click(&mut app, size, stack(&ctx));
        assert!(!app.factory_flow.expanded.contains(&key));
        assert_eq!(app.snapshot.as_ref().unwrap().tickets, original);
        assert!(app.settings.pending.is_empty());
        assert!(app.in_flight.is_empty());
    }

    #[test]
    fn persisted_infrastructure_destination_survives_the_overview_rename() {
        assert_eq!(
            serde_json::from_str::<Page>("\"Overview\"").unwrap(),
            Page::Infrastructure
        );
        assert_eq!(
            serde_json::from_str::<Page>("\"Infrastructure\"").unwrap(),
            Page::Infrastructure
        );
        for page in [Page::Overview, Page::Infrastructure] {
            assert_eq!(page.global(), page == Page::Infrastructure);
            let encoded = serde_json::to_string(&page).unwrap();
            assert_eq!(serde_json::from_str::<Page>(&encoded).unwrap(), page);
        }
    }

    #[test]
    fn tasks_have_their_own_surface_and_a_single_status_colored_pill() {
        let mut app = crate::tests::fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
        app.settings.page = Page::Overview;
        let output = frame(&mut app, egui::vec2(1800.0, 1000.0), vec![]);
        let fills: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Rect(rect) => Some(rect.fill),
                _ => None,
            })
            .collect();
        assert!(
            fills.contains(&design::FLOW_HEADER_FILL),
            "Neutral stage header"
        );
        assert!(fills.contains(&design::FLOW_TASK_FILL.gamma_multiply(0.8)), "Translucent blue task surface");
        assert!(!fills.contains(&design::FLOW_TASK_FILL), "No opaque idle task surface");
        let snapshot = app.snapshot.as_ref().unwrap();
        let tile = card(snapshot, &snapshot.tickets[0]);
        let border = card_border_color(
            snapshot,
            &tile,
            app.online && app.factory_flow.animations_enabled(),
            app.factory_flow.clock,
        );
        assert!(
            fills.contains(&border),
            "Identity stripe uses the card border color"
        );
        assert!(
            fills.contains(&design::pill_fill(crate::app::PURPLE)),
            "Colored question pill"
        );
        assert_ne!(design::FLOW_TASK_FILL, design::FLOW_HEADER_FILL);

        let mut s = (*app.snapshot.unwrap()).clone();
        s.commands.clear();
        s.streams.clear();
        s.tickets[0].execution_command = None;
        s.tickets[0].draft = true;
        s.tickets[0].status = TicketState::Draft;
        assert_eq!(card(&s, &s.tickets[0]).color(&s), MUTED);
        s.tickets[0].draft = false;
        s.tickets[0].status = TicketState::Validating;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), TicketState::Validating.label_de());
        assert_eq!(tile.color(&s), BLUE);
        s.tickets[0].status = TicketState::Ready;
        assert_eq!(card(&s, &s.tickets[0]).color(&s), GREEN);
        s.tickets[0].routing_note = "Orchestrator kann noch nicht starten".into();
        assert_eq!(card(&s, &s.tickets[0]).color(&s), GREEN);

        fn luminance(color: Color32) -> f32 {
            let linear = |value: u8| {
                let c = value as f32 / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
        }
        let contrast = |text, fill| (luminance(text) + 0.05) / (luminance(fill) + 0.05);
        assert!(contrast(design::FLOW_ACTION_TEXT, design::FLOW_ACTION_FILL) >= 4.5);
        for color in [
            MUTED,
            BLUE,
            AMBER,
            RED,
            GREEN,
            crate::app::PURPLE,
        ] {
            assert!(
                contrast(design::FLOW_STATUS_TEXT, design::pill_fill(color)) >= 4.5,
                "Pill contrast for {color:?}"
            );
        }
        assert!(app.settings.pending.is_empty());
        assert!(app.in_flight.is_empty());
    }

    #[test]
    fn overview_offers_the_rightmost_header_activity_toggle() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        let selected = app.settings.project;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut other = s.tickets[0].clone();
        other.id = TicketId::new();
        other.project_id = ProjectId::new();
        other.execution_command = None;
        s.tickets.push(other);
        let size = egui::vec2(1360.0, 900.0);
        let ctx = app.backend.context().clone();
        for _ in 0..4 {
            frame(&mut app, size, vec![]);
        }
        let (activity, right): (Rect, f32) = ctx.data(|d| (
            d.get_temp(egui::Id::new("test-flow-session-activity")).unwrap(),
            d.get_temp(egui::Id::new("test-flow-right-edge")).unwrap(),
        ));
        assert!((activity.right() - right).abs() < 1.0);
        let chat: Rect = ctx.data(|d|
            d.get_temp(egui::Id::new("test-header-new-chat")).unwrap());
        assert!(activity.left() > chat.right());
        assert!((activity.center().y - chat.center().y).abs() < 1.0);
        assert!((activity.width() - activity.height()).abs() < 1.0);

        let output = frame(&mut app, size, vec![]);
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::epaint::Shape::Text(text) if ["Animation", "weitere aktive Jobs", "erfolgreich gesamt", "Alle Projekte"]
                .iter().any(|label| text.galley.job.text.contains(label))
        )));
        let was_hidden = app.settings.hide_overview_session_activity;
        click(&mut app, size, activity);
        assert_ne!(app.settings.hide_overview_session_activity, was_hidden);
        click(&mut app, size, activity);
        assert_eq!(app.settings.hide_overview_session_activity, was_hidden);
        assert_eq!(app.settings.project, selected);
        assert!(app.factory_flow.animations_enabled());
        assert!(app.settings.pending.is_empty());
    }
    #[test]
    fn tile_tooltip_shows_prompt_metadata_and_ten_clipped_log_rows_without_headings() {
        let routing_note = "Kein Runner mit bestätigtem Projektstand: Online-Runner und Git-Quelle prüfen.";
        for size in [egui::vec2(1100.0, 720.0), egui::vec2(1800.0, 1000.0)] {
            let mut app = crate::tests::fixture();
            app.settings.page = Page::Overview;
            app.settings.hide_overview_session_activity = true;
            app.factory_flow.motion = false;
            let ctx = app.backend.context().clone();
            ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            s.questions.clear();
            let ticket = &mut s.tickets[0];
            ticket.key = "WOAI-7".into();
            ticket.routing_note = routing_note.into();
            let prompt = format!("Original prompt {}\nSecond paragraph", "long text ".repeat(60));
            ticket.prompt = Some(prompt.clone());
            let id = ticket.id;
            s.token_totals.by_intent.insert(id,987654);
            let root = s.commands[0].id;
            s.commands[0].agent_spec.as_mut().unwrap().profile.model_id = "test-model".into();
            let status = card(s, &s.tickets[0]).status_label(s).into_owned();
            let milestones = intent_milestones(s, &s.tickets[0]).summary();
            let long = format!("Log 10 {}", "long line ".repeat(100));
            let log_text = (0..10).map(|row| format!("Log {row}"))
                .chain(std::iter::once(long.clone())).collect::<Vec<_>>().join("\n\n");
            frame(&mut app, size, vec![]);
            app.factory_flow.activity.entry(root).or_default().request = Some(1);
            receive_activity(&mut app, root, 1, Ok(vec![(root, factory_protocol::ArchiveWindow {
                status: None,
                entries: vec![ArchivedMessage {
                    sequence: 1, sample_revision: 1, captured_unix_ms: 1,
                    message: serde_json::json!({"id":"response", "type":"assistant",
                        "text": log_text}),
                }],
                latest_sequence: 1, next_after: 1, next_before: None, more_newer: false, positions: Default::default(),order_pending:false,
            })]));

            frame(&mut app, size, vec![]);
            let tile = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id))).unwrap());
            frame(&mut app, size, vec![egui::Event::PointerMoved(tile.center())]);
            let output = (0..7).map(|_| frame(&mut app, size, vec![])).last().unwrap();
            let panel = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if r.fill == Color32::BLACK && !tile.contains_rect(r.rect) => Some(r.rect),
                _ => None,
            }).unwrap_or_else(|| {
                let mut text = vec![];
                for shape in &output.shapes {
                    crate::tests::shape_text(&shape.shape, &mut text);
                }
                panic!("hover should show logs even with inline activity disabled; tile={tile:?}, activity={:?}, text={text:?}", app.factory_flow.activity_lines(Some(root)));
            });
            assert!(Rect::from_min_size(Pos2::ZERO, size).contains_rect(panel));
            let text: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some((t, shape.clip_rect)),
                _ => None,
            }).collect();
            let log: Vec<_> = text.iter().filter(|(t, clip)| panel.contains(t.pos) && *clip == panel.shrink(ACTIVITY_PADDING)).collect();
            assert_eq!(log.len(), 10);
            for (row, (line, _)) in log.iter().enumerate() {
                assert!(line.galley.job.text.starts_with(&format!("Log {}", row + 1)));
                assert_eq!(line.galley.rows.len(), 1);
                assert!(!line.galley.elided);
            }
            let (last, clip) = log[9];
            assert!(last.pos.x + last.galley.size().x > clip.right());

            let tooltip_text = |label: &str| text.iter().find(|(t, _)| {
                t.galley.job.text.starts_with(label) && !tile.contains(t.pos)
            }).unwrap_or_else(|| panic!("Missing tooltip text: {label}")).0;
            assert!(text.iter().any(|(t,_)|t.galley.job.text.contains(routing_note)));
            for omitted in [&milestones] {
                assert!(text.iter().all(|(t, _)| !t.galley.job.text.contains(omitted)),
                    "Unexpected tooltip text: {omitted}");
            }
            for heading in [crate::tr!("Status"), crate::tr!("Prompt"),
                crate::tr!("Ausführung"), crate::tr!("Letzte Aktivität")] {
                assert!(text.iter().all(|(t, _)| tile.contains(t.pos) || t.galley.job.text != heading),
                    "Unexpected tooltip heading: {heading}");
            }
            let status = tooltip_text(&format!("WOAI-7: {}", design::flow_status_text(&status)));
            tooltip_text("987.654 Tks");
            let prompt = tooltip_text(&prompt);
            assert_eq!(prompt.galley.rows.len(), 5);
            assert!(prompt.galley.elided);
            let runner = tooltip_text("Runner: Test-Runner");
            let model = tooltip_text(&crate::tr!("Modell: {}", "test-model"));
            assert!((runner.pos.y - model.pos.y).abs() < 1.0 && runner.pos.x < model.pos.x);
            assert!(status.pos.y < prompt.pos.y);
            assert!(prompt.pos.y + prompt.galley.size().y < runner.pos.y && runner.pos.y < panel.top());
        }
    }

    #[test]
    fn question_answer_preview_preserves_unicode_from_the_archive() {
        let mut app = crate::tests::fixture();
        let root = app.snapshot.as_ref().unwrap().commands[0].id;
        for answer in ["Standardlizenz bestätigen", "ÄÖÜ äöü ß € 日本語", "Originaltext: Ã¤"] {
            let question = "Welche Lizenz soll verwendet werden?";
            let message = serde_json::json!({"id":"response", "type":"assistant", "content":[
                {"type":"tool", "name":"question", "state":{
                    "status":"completed",
                    "input":{"questions":[{"header":"Lizenz", "question":question,
                        "options":[{"label":answer}]}]},
                    "metadata":{"answers":[[answer]]},
                    "content":[{"type":"text", "text":format!(
                        "User has answered your questions: \"{question}\"=\"{answer}\". You can now continue with the user's answers in mind."
                    )}]
                }},
                {"type":"tool", "name":"shell", "state":{"status":"completed"}}
            ]});
            let entry = Arc::new(ArchivedMessage {
                sequence: 1, sample_revision: 1, captured_unix_ms: 0, message,
            });
            let lines = crate::conversation::preview_lines(&mut app, root, vec![(root, entry)], 3);
            let texts: Vec<_> = lines.iter().map(|line| line.job.text.as_str()).collect();
            assert_eq!(texts, [crate::tr!("Antwort"), answer, &format!("+ {}", crate::tr!("1 Befehl"))]);
        }
    }

    #[test]
    fn session_activity_uses_three_text_rows_and_the_checkbox_restores_compact_cards() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let ticket = snapshot.tickets[0].id;
        let root = snapshot.commands[0].id;
        let archive = |app: &mut App, revision, messages: Vec<serde_json::Value>| {
            app.factory_flow.activity.entry(root).or_default().request = Some(revision);
            receive_activity(app, root, revision, Ok(vec![(root, factory_protocol::ArchiveWindow {
                status: None,
                entries: messages.into_iter().enumerate().map(|(index, message)| ArchivedMessage {
                    sequence: index as u64 + 1, sample_revision: revision, captured_unix_ms: index as u64, message,
                }).collect(),
                latest_sequence: revision, next_after: revision, next_before: None, more_newer: false, positions: Default::default(),order_pending:false,
            })]));
        };
        let long = "Letzte Ausgabe ".repeat(30);
        let tool_group = format!("+ {}", crate::tr!("1 Befehl"));
        let ctx = app.backend.context().clone();
        let card = || ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", ticket))).unwrap());
        for size in [egui::vec2(1100.0, 720.0), egui::vec2(1800.0, 1000.0)] {
            let read = |output: &egui::FullOutput| output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if r.fill == Color32::BLACK && card().contains_rect(r.rect) => Some(r.rect),
                _ => None,
            });
            frame(&mut app, size, vec![]);
            let compact = card();
            archive(&mut app, 1, vec![
                serde_json::json!({"id":"prompt", "type":"user", "text":"Nicht mehr sichtbar"}),
                serde_json::json!({"id":"response", "type":"assistant", "content":[
                    {"type":"tool", "name":"shell", "state":{"status":"completed"}},
                    {"type":"text", "text":format!("**{}**\n\nNeue Zeile", long.trim_end())}
                ]}),
            ]);
            let visible = frame(&mut app, size, vec![]);
            let panel = read(&visible).expect("Black activity panel inside the card");
            assert!(card().height() > compact.height());
            let lines: Vec<_> = visible.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if panel.contains(t.pos) =>
                    Some((t.galley.rows[0].text(), t.galley.rows.len())),
                _ => None,
            }).collect();
            assert_eq!(lines.len(), 3, "{lines:?}");
            assert_eq!(lines[0], (tool_group.clone(), 1));
            assert_eq!(lines[1], (long.trim_end().into(), 1));
            assert_eq!(lines[2], ("Neue Zeile".into(), 1));
            archive(&mut app, 2, vec![serde_json::json!({"id":"response", "type":"assistant", "text":"Neue Tool-Aktivität"})]);
            let live = frame(&mut app, size, vec![]);
            assert!(live.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Neue Tool-Aktivität")));
            assert_eq!(read(&live).unwrap().height(), panel.height());
            archive(&mut app, 3, vec![serde_json::json!({"id":"response", "type":"assistant", "text":long})]);
            let single = frame(&mut app, size, vec![]);
            let line = single.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.job.text.starts_with("Letzte Ausgabe") => Some((t, shape.clip_rect)),
                _ => None,
            }).unwrap();
            assert_eq!(line.0.galley.rows.len(), 1);
            assert!(line.0.pos.x + line.0.galley.size().x > line.1.right());
            assert!(line.1.right() < panel.right());
            assert!(single.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(t)
                if t.galley.job.text == "Implementer" && (t.pos.x-panel.left()).abs()<1.0
                    && t.pos.y < panel.top() && t.pos.y > panel.top()-ACTIVITY_HEADER_HEIGHT-1.0)));
            let checkbox = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new("test-flow-session-activity")).unwrap());
            click(&mut app, size, checkbox);
            let hidden = frame(&mut app, size, vec![]);
            assert!(app.settings.hide_overview_session_activity && read(&hidden).is_none());
            assert_eq!(card().height(), compact.height());
            click(&mut app, size, checkbox);
            assert!(!app.settings.hide_overview_session_activity);
            archive(&mut app, 4, vec![]);
            assert!(read(&frame(&mut app, size, vec![])).is_none());
        }
    }

    #[test]
    fn indexed_overview_follows_the_active_agent_and_ignores_server_captions() {
        let mut app=crate::tests::fixture();
        app.settings.page=Page::Overview;
        app.settings.hide_overview_session_activity=false;
        app.factory_flow.motion=false;
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
        snapshot.questions.clear();
        snapshot.commands[0].state=CommandState::Accepted;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Running;
        let ticket=snapshot.tickets[0].id;
        let implementer=snapshot.commands[0].id;
        let mut review=snapshot.commands[0].clone();
        review.id=CommandId::new();
        review.agent_spec.as_mut().unwrap().role="reviewer".into();
        review.agent_spec.as_mut().unwrap().review_of=Some(ticket);
        let reviewer=review.id;
        snapshot.commands.push(review);
        let caption="$ read crates/factory-gui/src/app.rs";
        snapshot.intent_session_activity.insert(ticket,caption.into());
        let size=egui::vec2(1800.0,1000.0);
        let texts=|app: &mut App| {
            let mut text=Vec::new();
            for shape in frame(app,size,vec![]).shapes {crate::tests::shape_text(&shape.shape,&mut text);}
            text
        };
        let seed=|app: &mut App, id, text: &str| {
            app.factory_flow.activity.entry(id).or_default().lines=vec![
                LayoutJob::simple(text.into(), activity_font(), Color32::LIGHT_GRAY, f32::INFINITY).into()];
        };
        texts(&mut app);
        seed(&mut app, implementer, "Implementation output");
        let text=texts(&mut app);
        assert!(text.iter().any(|t|t=="Implementation output"));
        assert!(!text.iter().any(|t|t==caption));

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status=TicketState::Validating;
        assert!(!texts(&mut app).iter().any(|t|t=="Implementation output"));
        seed(&mut app, reviewer, "Review output");
        let text=texts(&mut app);
        assert!(text.iter().any(|t|t=="Reviewer") && text.iter().any(|t|t=="Review output"));
        assert!(!text.iter().any(|t|t==caption));
    }

    #[test]
    fn server_rollback_clears_the_preview_and_ignores_an_in_flight_archive() {
        use crate::backend::Event;
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.event_cursor = 10;
        let root = snapshot.commands[0].id;
        let mut rolled_back = snapshot.clone();
        rolled_back.boot_id = BootId::new();
        rolled_back.event_cursor = 5;

        app.factory_flow.activity.insert(root, ActivityPreview {
            request: Some(42),
            lines: vec![LayoutJob::simple("Before rollback".into(), activity_font(), Color32::LIGHT_GRAY, f32::INFINITY).into()],
            ..Default::default()
        });
        app.backend.emit_for_test(Event::Snapshot(Ok(rolled_back)));
        app.backend.emit_for_test(Event::OverviewArchive(root, 42, Ok(vec![])));
        app.receive();

        assert!(!app.factory_flow.activity.contains_key(&root));
    }

    #[test]
    fn working_waiting_and_error_cards_paint_at_their_click_target_during_animation() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context();
        let snapshot = app.snapshot.as_ref().unwrap();
        let mut ticket = snapshot.tickets[0].clone();
        let base = Rect::from_min_size(egui::pos2(32.0, 32.0), design::FLOW_CARD_SIZE);
        for status in [TicketState::InProgress, TicketState::ImplementationNeedsReply, TicketState::HandoffBlocked] {
            ticket.status = status;
            let mut tile = card(snapshot, &ticket);
            tile.working = status == TicketState::InProgress;
            // Cancel the ticket-specific phase offset to sample the old motion peaks.
            let period = match status {
                TicketState::InProgress => 2800,
                TicketState::ImplementationNeedsReply => 6700,
                _ => 2900,
            };
            let clock = period - ticket.id.0.as_u128() as u64 % period + 300;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = draw_card(ui, snapshot, &tile, &[], base, base.width(), None, None, true, clock);
                    assert_eq!(response.rect, base);
                });
            });
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(r) if r.rect == base && r.fill == design::tile_fill(design::FLOW_TASK_FILL))),
                "{status:?} card must be painted at its click target");
        }
    }
}
