//! Presentation only. Resolve against the live presence on every frame, after
//! the workflow has chosen its label, glyph and time-dependent color.
use crate::{app::MUTED, design, model};
use egui::Color32;
use factory_core::*;
use factory_protocol::{
    directs::{Direct, DirectState},
    Snapshot,
};

#[derive(Clone, Copy, Default)]
pub(crate) struct Offline<'a>(Option<&'a str>);

pub(crate) fn marked(name: &str) -> String {
    crate::tr!("{} (offline)", name)
}

impl<'a> Offline<'a> {
    pub fn assigned(s: &'a Snapshot, id: Option<RunnerId>) -> Self {
        Self(
            s.runners
                .iter()
                .find(|r| Some(r.id) == id && r.connection == ConnectionState::Unreachable)
                .map(|r| {
                    s.runner_names
                        .get(&r.id)
                        .filter(|name| !name.is_empty())
                        .unwrap_or(&r.name)
                        .as_str()
                }),
        )
    }

    pub fn intent(s: &'a Snapshot, t: &Ticket) -> Self {
        Self::intent_with_run(s, t, model::current_intent_run(s, t))
    }

    pub fn intent_with_run(s: &'a Snapshot, t: &Ticket, current: Option<&RunnerCommand>) -> Self {
        if !active(t.status) {
            return Self::default();
        }
        Self::assigned(s, intent_runner(s, t, current))
    }

    pub fn direct(s: &'a Snapshot, d: &Direct, status: &design::SessionTabStatus) -> Self {
        if d.state != DirectState::Open || status.color == crate::app::GREEN || d.release_agent {
            return Self::default();
        }
        let id = s
            .commands
            .iter()
            .find(|c| Some(c.id) == d.current_command_id)
            .map(|c| c.runner_id)
            .or_else(|| d.selection.as_ref().map(|selection| selection.runner_id));
        Self::assigned(s, id)
    }

    pub fn is_offline(self) -> bool {
        self.0.is_some()
    }

    pub fn color(self, normal: Color32) -> Color32 {
        if self.0.is_some() {
            MUTED
        } else {
            normal
        }
    }

    pub fn name(self) -> Option<String> {
        self.0.map(marked)
    }

    pub fn metadata(self, text: String) -> String {
        match self.name() {
            Some(name) => format!("{name} · {text}"),
            None => text,
        }
    }

    pub fn label(self, label: &str) -> String {
        if self
            .0
            .is_some_and(|name| label.ends_with(&format!(": {name}")))
        {
            return marked(label);
        }
        label.to_owned()
    }

    pub fn tab(self, mut status: design::SessionTabStatus) -> design::SessionTabStatus {
        status.color = self.color(status.color);
        if self.0.is_some() {
            if let Some(label) = &mut status.label {
                *label = self.label(label).into();
            }
        }
        status
    }

    pub fn phase(self, status: design::RunTabStatus) -> design::RunTabStatus {
        use design::RunTabStatus::*;
        match status {
            Working(c) => Working(self.color(c)),
            Glyph(g, c, l) => Glyph(g, self.color(c), l),
            other => other,
        }
    }

    pub fn footer(self, footer: &mut crate::dialogs::SessionPromptFooter) {
        let Some(runner) = self.0 else { return };
        footer.runner_offline = true;
        if let Some((_, color)) = &mut footer.sync_status {
            *color = MUTED;
        }
        if let Some((label, color)) = &mut footer.status {
            *color = MUTED;
            *label = self.label(label).into();
            if label.ends_with(&format!(": {}", marked(runner))) {
                return;
            }
        }
        if footer.details.ends_with(runner) {
            footer.details = marked(&footer.details);
        } else {
            if !footer.details.is_empty() {
                footer.details.push_str(" · ");
            }
            footer.details.push_str(&marked(runner));
        }
    }
}

pub(crate) fn active(state: TicketState) -> bool {
    !matches!(state, TicketState::Cancelled | TicketState::Draft)
        && (!state.completed() || state.permits("accept"))
}

pub(crate) fn intent_runner(
    s: &Snapshot,
    t: &Ticket,
    current: Option<&RunnerCommand>,
) -> Option<RunnerId> {
    if t.status.is_candidate_phase() {
        return None;
    }
    if t.status.overview() == IntentOverviewColumn::Orchestrator && t.requested_runner.is_some() {
        return t.requested_runner;
    }
    model::live_intent_command(s, t, current)
        .or(current)
        .or_else(|| {
            s.commands
                .iter()
                .find(|c| Some(c.id) == t.execution_command)
        })
        .or_else(|| {
            s.commands
                .iter()
                .find(|c| Some(c.id) == t.requested_session)
        })
        .map(|c| c.runner_id)
        .or(t.requested_runner)
        .or_else(|| {
            s.streams
                .iter()
                .rev()
                .find(|stream| stream.ticket_ids.contains(&t.id))
                .map(|stream| stream.runner_id)
        })
}
