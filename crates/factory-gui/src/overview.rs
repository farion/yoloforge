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
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/overview/support/imports_12.rs"));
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
#[path = "../tests/unit/overview/tests.rs"]
mod tests;
