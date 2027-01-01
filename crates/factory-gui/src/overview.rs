//! Live task flow. Motion follows observed states, never simulated progress.
use crate::conversation::PreviewLine;
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, PURPLE, RED},
    design,
    model::{
        command_project, current_intent_run, intent_analyzing, intent_run_role,
        intent_status_description, needs_answer, session_status, task_command, task_display_status,
        task_intent_source, task_intent_text, Page,
    },
};
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/overview/support/imports_12.rs"
));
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
                icons::CLOCK,
                if self == Self::Waiting { AMBER } else { BLUE },
                crate::tr!("Wartende Intents"),
            ),
            _ => self.indicator(),
        }
    }

    pub(crate) fn from_indexed(
        attention: factory_protocol::desktop_reads::OverviewAttention,
        acceptance: bool,
        yellow_at: Option<u64>,
        now: u64,
    ) -> Self {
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
            Self::Working => {
                return design::RowIndicator::Activity(BLUE, crate::tr!("Factory arbeitet"))
            }
            Self::Waiting => (icons::CLOCK, AMBER, crate::tr!("Wartende Intents")),
            Self::WaitingNormal => (icons::CLOCK, BLUE, crate::tr!("Wartende Intents")),
            Self::Blocked => (
                icons::WARNING_CIRCLE,
                RED,
                crate::tr!("Blockierte oder fehlgeschlagene Intents"),
            ),
            Self::Questions => (
                icons::QUESTION,
                PURPLE,
                crate::tr!("Antwort oder Entscheidung erforderlich"),
            ),
            Self::WaitingAcceptance => (
                design::ACCEPTANCE_ICON,
                PURPLE,
                crate::tr!("Warten auf Abnahme"),
            ),
            Self::Completed => (
                icons::CHECK_CIRCLE,
                GREEN,
                crate::tr!("Nur erledigte Intents"),
            ),
        };
        design::RowIndicator::Status(icon, color, hint)
    }
}

pub(crate) fn navigation(
    ui: &mut egui::Ui,
    selected: bool,
    attention: Option<FactoryAttention>,
    motion: bool,
) -> egui::Response {
    let page = Page::Overview;
    match attention.map(FactoryAttention::indicator) {
        Some(design::RowIndicator::Activity(color, hint)) => design::navigation_row_with_activity(
            ui,
            page.icon(),
            page.title(),
            selected,
            motion,
            color,
            hint,
        ),
        Some(design::RowIndicator::Status(icon, color, hint)) => {
            design::navigation_row_with_status_icon(
                ui,
                page.icon(),
                page.title(),
                selected,
                icon,
                color,
                hint,
            )
        }
        None => {
            design::navigation_row_with_icon(ui, Some(page.icon()), page.title(), selected, None)
        }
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
    pub(crate) fn project_overview_attention(
        &self,
        snapshot: Option<&Snapshot>,
        project: ProjectId,
    ) -> Option<FactoryAttention> {
        if !self.online {
            return None;
        }
        let snapshot = snapshot?;
        if let Some(entry) = self.project_picker.get(&project) {
            return entry.overview_attention.map(|state| {
                FactoryAttention::from_indexed(
                    state,
                    entry.overview_waiting_acceptance,
                    entry.overview_wait_yellow_at_ms,
                    now_ms(),
                )
            });
        }
        if crate::model::server_supports(snapshot, factory_protocol::desktop_reads::CAPABILITY) {
            let counts = self
                .navigation_counts
                .as_ref()
                .filter(|counts| counts.project_id == project)?;
            return counts.overview_attention.map(|state| {
                FactoryAttention::from_indexed(
                    state,
                    counts.overview_waiting_acceptance,
                    counts.overview_wait_yellow_at_ms,
                    now_ms(),
                )
            });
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
    relations: Option<TicketId>,
    relation_offscreen: BTreeSet<TicketId>,
    order_request:
        Option<tokio::sync::oneshot::Receiver<Result<serde_json::Value, crate::backend::Failure>>>,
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
    sources: Vec<CommandId>,
    dirty: bool,
    revisions: Vec<(CommandId, u64)>,
    entries: Vec<(CommandId, std::sync::Arc<ArchivedMessage>)>,
    positions: BTreeMap<String, (u64, u64)>,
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
            relations: None,
            relation_offscreen: BTreeSet::new(),
            order_request: None,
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
        if t == 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * (t * t * (3.0 - 2.0 * t))
    }
}

impl FlowState {
    pub(crate) fn animations_enabled(&self) -> bool {
        #[cfg(test)]
        {
            self.motion
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    pub fn cancel_activity_requests(&mut self) {
        for preview in self.activity.values_mut() {
            preview.request = None;
            preview.dirty = true;
        }
    }

    pub(crate) fn archive_changed(&mut self, source: Option<CommandId>) {
        for preview in self.activity.values_mut() {
            if source.is_none_or(|id| preview.sources.contains(&id)) {
                preview.dirty = true;
            }
        }
    }

    pub fn clear_activity(&mut self) {
        self.activity.clear();
    }

    pub(crate) fn activity_lines(&self, execution: Option<CommandId>) -> Option<&[PreviewLine]> {
        self.activity
            .get(&execution?)
            .map(|preview| preview.lines.as_slice())
            .filter(|lines| !lines.is_empty())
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
            let clock = if position.realtime {
                self.dismissal_clock
            } else {
                self.clock
            };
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
        let Some(&id) = self.accept_requests.get(&request) else {
            return;
        };
        if let Some(error) = error {
            let was_hidden = self.hidden.remove(&id);
            self.close_errors.insert(id, error.to_owned());
            if was_hidden {
                let progress = self
                    .departures
                    .remove(&id)
                    .map(|card| self.progress(card.since))
                    .unwrap_or(1.0);
                self.returning.insert(id, (self.dismissal_clock, progress));
            }
        } else {
            self.hidden.insert(id);
            self.close_errors.remove(&id);
            self.accepted.insert(id);
        }
        if !retrying {
            self.accept_requests.remove(&request);
        }
    }

    fn progress(&self, since: u64) -> f32 {
        if !self.animations_enabled() {
            return 1.0;
        }
        let t = (self.dismissal_clock.saturating_sub(since) as f32 / design::FLOW_TRANSITION_MS)
            .clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn reconcile_cards(&mut self, present: &BTreeSet<TicketId>) {
        for (&id, card) in &self.visible {
            if !present.contains(&id) {
                self.departures.entry(id).or_insert_with(|| DepartingCard {
                    since: self.dismissal_clock,
                    ..card.clone()
                });
            }
        }
        self.visible.retain(|id, _| present.contains(id));
        let clock = self.dismissal_clock;
        self.departures.retain(|id, card| {
            !present.contains(id)
                && clock.saturating_sub(card.since) < design::FLOW_TRANSITION_MS as u64
        });
        self.returning.retain(|_, (since, _)| {
            clock.saturating_sub(*since) < design::FLOW_TRANSITION_MS as u64
        });
    }

    fn changed_lanes(&mut self, lanes: &[Lane<'_>]) -> [bool; 4] {
        let stages: BTreeMap<_, _> = lanes
            .iter()
            .flat_map(|lane| lane.cards.iter().map(|card| (card.ticket.id, lane.stage)))
            .collect();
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
            let from = if animate {
                entry.at(if entry.realtime {
                    self.dismissal_clock
                } else {
                    self.clock
                })
            } else {
                target
            };
            let realtime = self.dismissal_lanes[stage as usize];
            *entry = Motion {
                stage,
                from,
                to: target,
                since: if realtime {
                    self.dismissal_clock
                } else {
                    self.clock
                },
                realtime,
            };
        } else if entry.to != target {
            // Unrelated changes (such as an inline preview resizing) aren't
            // phase transitions. Preserve any motion already in progress.
            entry.from = target + (entry.from - entry.to);
            entry.to = target;
        }
        entry.at(if entry.realtime {
            self.dismissal_clock
        } else {
            self.clock
        })
    }
}

pub(crate) fn receive_activity(
    app: &mut App,
    execution: CommandId,
    request: u64,
    result: Result<Vec<(CommandId, factory_protocol::ArchiveWindow)>, String>,
) {
    let Some(preview) = app
        .factory_flow
        .activity
        .get_mut(&execution)
        .filter(|p| p.request == Some(request))
    else {
        return;
    };
    preview.request = None;
    let Ok(windows) = result else {
        preview.dirty = true;
        preview.next_poll = Some(Instant::now() + Duration::from_secs(2));
        return;
    };
    let revisions: Vec<_> = windows
        .iter()
        .map(|(id, window)| (*id, window.latest_sequence))
        .collect();
    if preview.revisions == revisions {
        return;
    }
    preview.revisions = revisions;
    preview.entries.clear();
    preview.positions.clear();
    for (id, window) in windows {
        preview.merge(id, &window);
    }
    render_activity(app, execution);
}

impl ActivityPreview {
    fn merge(&mut self, source: CommandId, window: &factory_protocol::ArchiveWindow) {
        for entry in &window.entries {
            if let Some(id) = entry.message["id"].as_str() {
                let position = window
                    .positions
                    .get(&entry.sequence)
                    .copied()
                    .unwrap_or(entry.sequence);
                if self
                    .positions
                    .get(id)
                    .is_none_or(|(_, seen)| *seen <= window.latest_sequence)
                {
                    self.positions
                        .insert(id.to_owned(), (position, window.latest_sequence));
                }
            }
            self.entries
                .push((source, std::sync::Arc::new(entry.clone())));
        }
    }
}

pub(crate) fn push_activity(
    app: &mut App,
    source: CommandId,
    window: &factory_protocol::ArchiveWindow,
) {
    let mut changed = Vec::new();
    for (&execution, preview) in &mut app.factory_flow.activity {
        if !preview.sources.contains(&source) {
            continue;
        }
        if preview.request.is_some() || window.more_newer {
            preview.dirty = true;
            continue;
        }
        let Some((_, cursor)) = preview.revisions.iter_mut().find(|(id, _)| *id == source) else {
            preview.dirty = true;
            continue;
        };
        // Replayed frames can arrive out of sequence. Resolve each message
        // by identity rather than dropping a whole frame at the high-water mark.
        *cursor = (*cursor).max(window.latest_sequence);
        if !window.entries.is_empty() {
            preview.merge(source, window);
            changed.push(execution);
        }
    }
    for execution in changed {
        render_activity(app, execution);
    }
}

fn render_activity(app: &mut App, execution: CommandId) {
    let root = app
        .snapshot
        .as_ref()
        .and_then(|s| s.commands.iter().find(|c| c.id == execution))
        .map_or(execution, RunnerCommand::session_root);
    let preview = app.factory_flow.activity.get_mut(&execution).unwrap();
    let positions = preview
        .positions
        .iter()
        .map(|(id, (pos, _))| (id.clone(), *pos))
        .collect();
    let mut entries =
        crate::conversation::ordered_messages(preview.entries.drain(..), false, Some(&positions));
    // Bound the passive card's working set independently of session history.
    entries.drain(..entries.len().saturating_sub(128));
    let retained: BTreeSet<_> = entries
        .iter()
        .filter_map(|(_, m)| m.message["id"].as_str())
        .collect();
    preview
        .positions
        .retain(|id, _| retained.contains(id.as_str()));
    preview.entries = entries.clone();
    let lines = crate::conversation::preview_lines(app, root, entries, TOOLTIP_ACTIVITY_ROWS);
    app.factory_flow.activity.get_mut(&execution).unwrap().lines = lines;
}

fn activity_sources(s: &Snapshot, run: &RunnerCommand) -> Vec<CommandId> {
    let mut sources = Vec::new();
    let mut next = Some(run.id);
    for _ in 0..3 {
        let Some(id) = next.filter(|id| !sources.contains(id)) else {
            break;
        };
        sources.push(id);
        next = s.commands.iter().find(|c| c.id == id).and_then(|c| {
            c.agent_spec
                .as_ref()?
                .continuation
                .as_ref()
                .map(|link| link.previous_command_id)
        });
    }
    sources
}

pub(crate) fn poll_activity(ui: &egui::Ui, app: &mut App, s: &Snapshot, runs: BTreeSet<CommandId>) {
    if !app.online || runs.is_empty() {
        return;
    }
    let now = Instant::now();
    let mut slots = 4usize.saturating_sub(
        app.factory_flow
            .activity
            .values()
            .filter(|p| p.request.is_some())
            .count(),
    );
    let mut commands: Vec<_> = s.commands.iter().filter(|c| runs.contains(&c.id)).collect();
    commands.sort_by_key(|c| {
        app.factory_flow
            .activity
            .get(&c.id)
            .and_then(|p| p.next_poll)
    });
    for command in commands {
        let preview = app.factory_flow.activity.entry(command.id).or_default();
        if preview.request.is_some() {
            continue;
        }
        let sources = activity_sources(s, command);
        if !preview.dirty && preview.sources == sources {
            continue;
        }
        if let Some(next) = preview.next_poll.filter(|next| *next > now) {
            ui.ctx().request_repaint_after(next - now);
            continue;
        }
        if slots == 0 {
            continue;
        }
        let request = app.next_request;
        if app.backend.overview_archive(
            command.id,
            request,
            sources.clone(),
            preview.revisions.clone(),
        ) {
            app.next_request += 1;
            slots -= 1;
            preview.request = Some(request);
            preview.sources = sources;
            preview.dirty = false;
            preview.next_poll = Some(now + Duration::from_secs(2));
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
    command
        .agent_spec
        .as_ref()
        .is_some_and(|spec| spec.role == APPROVED_PUBLICATION_ROLE)
}

struct Card<'a> {
    ticket: &'a Ticket,
    offline: crate::runner_status::Offline<'a>,
    command: Option<&'a RunnerCommand>,
    stage: Stage,
    waiting: bool,
    failure: Option<&'static str>,
    active: bool,
    working: bool,
    success: bool,
    runner_wait: Option<String>,
    explanation: String,
}

struct Lane<'a> {
    key: String,
    icon: &'static str,
    title: String,
    stage: Stage,
    cards: Vec<Card<'a>>,
}

const HEADER_HEIGHT: f32 = 54.0;
const CANVAS_TOP: f32 = 12.0;
const CANVAS_SIDE_INSET: f32 = 12.0;

const CARD_INSET: f32 = design::FLOW_CARD_INSET as f32;

const ACTIVITY_ROWS: usize = 3;
const TOOLTIP_ROWS: usize = 5;
const TOOLTIP_ACTIVITY_ROWS: usize = 10;
const ACTIVITY_PADDING: f32 = 6.0;

#[cfg(test)]
#[path = "../tests/unit/overview/tests.rs"]
mod tests;

#[path = "overview/canvas.rs"]
mod canvas;
#[path = "overview/cards.rs"]
mod cards;
#[path = "overview/lanes.rs"]
mod lanes;
mod ordering;
mod relationships;
#[cfg(test)]
use canvas::missing_validation;
pub use canvas::show;
pub(crate) use canvas::show_loading;
#[cfg(test)]
use canvas::validation_notice;
use cards::activity_font;
use cards::activity_height;
#[cfg(test)]
use cards::card_actor;
use cards::card_border_color;
use cards::card_height;
pub(crate) use cards::card_model_label;
#[cfg(test)]
use cards::card_title;
use cards::close_error_height;
use cards::draw_card;
use cards::edge;
pub(crate) use cards::inline_activity;
use cards::last_lines;
pub(crate) use cards::overview_activity_run;
use cards::overview_git_commands;
use cards::overview_question_command;
use cards::text;
pub(crate) use lanes::agent_running;
use lanes::card;
#[cfg(test)]
use lanes::flow_cards;
use lanes::header_fill;
pub(crate) use lanes::intent_card_appearance;
pub(crate) use lanes::intent_milestones;
pub(crate) use lanes::intent_status_label;
use lanes::lanes;
use lanes::orchestration_active;
