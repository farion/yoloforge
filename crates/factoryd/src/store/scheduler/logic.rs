//! Scheduler decisions without storage, clocks or services.
//! The Store supplies facts; this module owns the decision used in production.
use super::*;

/// A prepared stream keeps its assigned Git base through the first turn.
/// Only new assignments use the latest project head.
pub(super) fn preparation_complete(assigned: bool, state: CommandState, baseline: bool) -> bool {
    match state {
        CommandState::Succeeded => assigned || baseline,
        CommandState::Failed => baseline,
        _ => false,
    }
}

/// Reevaluate transient waits before attempting runner/source selection.
/// Concrete errors and queued modes with their own continuation context survive.
pub(super) fn capacity_wait(status: TicketState) -> bool {
    matches!(
        status,
        TicketState::Backlog
            | TicketState::Ready
            | TicketState::WaitingCapacity
            | TicketState::WaitingSource
            | TicketState::WaitingSynchronization
            | TicketState::WaitingRunner
    )
}

#[derive(Clone, Copy, Default)]
pub(super) struct Hardware {
    pub cpus: u32,
    pub memory: u64,
}

impl Hardware {
    fn power(self) -> (u64, u64, u32) {
        // Approximate build capacity: allow about 2 GiB per logical CPU.
        // Unlike CPU utilization or free RAM, this score does not fluctuate with load.
        let memory_slots = (self.memory / (2 * 1024 * 1024 * 1024)).max(1);
        let cpu_slots = if self.cpus == 0 {
            u64::from(self.memory > 0)
        } else {
            u64::from(self.cpus)
        };
        (cpu_slots.min(memory_slots), self.memory, self.cpus)
    }

    /// Unknown hardware has no slot to count on, so it never counts as free.
    /// Only Intents occupy slots, as in `strongest`.
    fn has_free_slot(self, load: Load) -> bool {
        (load.intents as u64) < self.power().0
    }
}

/// CPU is a bounded, continuous secondary penalty, not an eligibility gate.
/// Keep full weight for one telemetry interval, then fade to the Runner lease.
/// Missing, invalid and future samples are neutral. No running work is moved.
/// Units are 0.001 percentage points, making the comparison integer-only.
pub(super) fn cpu_pressure(percent: Option<f64>, captured_ms: Option<u64>, now: u64) -> u64 {
    let Some((percent, age)) = percent.zip(captured_ms.and_then(|ms| now.checked_sub(ms))) else {
        return 0;
    };
    if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
        return 0;
    }
    let fade = factory_core::RUNNER_LEASE_MS - factory_core::HEARTBEAT_INTERVAL.as_millis() as u64;
    let weight = factory_core::RUNNER_LEASE_MS.saturating_sub(age).min(fade);
    ((percent * 1000.0).round() as u64) * weight / fade
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Load {
    pub intents: usize,
    pub chats: usize,
}

/// Waiting questions and settled/idle turns are not executing chat load.
/// Missing progress on a newly accepted command is still active, just as on
/// the desktop's live-agent projection.
pub(super) fn working_chat(accepted: bool, phase: Option<&str>, waiting: bool) -> bool {
    accepted && !waiting && matches!(phase, None | Some("starting" | "running" | "finalizing"))
}

/// One execution slot per stream, regardless of project, preparation, agent
/// command or continuation. Store supplies only reserved/running slots and
/// chats with outstanding agent turns, not idle chat roots.
pub(super) fn occupancy(
    slots: impl IntoIterator<Item = (RunnerId, StreamId, bool)>,
) -> BTreeMap<RunnerId, Load> {
    let mut loads = BTreeMap::<RunnerId, Load>::new();
    for (runner, _, intent) in slots.into_iter().collect::<BTreeSet<_>>() {
        let load = loads.entry(runner).or_default();
        if intent {
            load.intents += 1;
        } else {
            load.chats += 1;
        }
    }
    loads
}

/// Projected Intent occupancy / hardware slots is authoritative. Only when
/// equal, compare working chats / slots with a bounded CPU penalty (1..1.5),
/// then hardware and stable ID. Neither external CPU nor chats can reverse
/// a lower Intent occupancy. Existing assignments are never moved here.
pub(super) fn strongest(
    runners: impl IntoIterator<Item = (RunnerId, Hardware, Load, u64)>,
) -> Option<RunnerId> {
    runners
        .into_iter()
        .min_by(
            |(a_id, a_hardware, a_active, a_cpu), (b_id, b_hardware, b_active, b_cpu)| {
                let (a, b) = (a_hardware.power(), b_hardware.power());
                ((a_active.intents as u128 + 1) * u128::from(b.0))
                    .cmp(&((b_active.intents as u128 + 1) * u128::from(a.0)))
                    .then_with(|| {
                        ((a_active.chats as u128 + 1)
                            * u128::from(b.0)
                            * u128::from(200_000 + (*a_cpu).min(100_000)))
                        .cmp(
                            &((b_active.chats as u128 + 1)
                                * u128::from(a.0)
                                * u128::from(200_000 + (*b_cpu).min(100_000))),
                        )
                    })
                    .then(b.cmp(&a))
                    .then(a_active.intents.cmp(&b_active.intents))
                    .then(a_id.cmp(b_id))
            },
        )
        .map(|(id, _, _, _)| id)
}

/// Like `strongest`, but first among the runners with a free slot that lack the
/// fewest MCPs the Intent needs. MCPs are optional tools: without such a runner
/// the load alone decides, and the Intent starts without them.
pub(super) fn strongest_with_mcps(
    runners: Vec<(RunnerId, Hardware, Load, u64)>,
    missing: &BTreeMap<RunnerId, usize>,
) -> Option<RunnerId> {
    let lacks = |id: &RunnerId| missing.get(id).copied().unwrap_or(0);
    let most = runners.iter().map(|(id, ..)| lacks(id)).max()?;
    let free =
        |(_, hardware, load, _): &&(RunnerId, Hardware, Load, u64)| hardware.has_free_slot(*load);
    let fewest = runners
        .iter()
        .filter(free)
        .map(|(id, ..)| lacks(id))
        .min()
        .unwrap_or(most);
    if fewest == most {
        return strongest(runners);
    }
    strongest(
        runners
            .iter()
            .filter(free)
            .filter(|(id, ..)| lacks(id) == fewest)
            .copied(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RestartDisposition {
    Safe,
    FencePending,
    Reject,
}

pub(super) struct RestartFacts {
    pub kind: CommandKind,
    pub state: CommandState,
    pub baseline: bool,
    pub stopped: bool,
    pub current_execution: bool,
    pub reboot_stopped: bool,
    pub runtime_bound: bool,
}

pub(super) fn restart_disposition(facts: RestartFacts) -> RestartDisposition {
    if facts.baseline
        || facts.stopped
        || (facts.kind == CommandKind::PrepareWorkspace
            && matches!(facts.state, CommandState::Succeeded | CommandState::Failed))
    {
        return RestartDisposition::Safe;
    }
    if facts.current_execution
        && (facts.kind == CommandKind::RunAgent
            || facts.kind == CommandKind::PrepareWorkspace && facts.state == CommandState::Pending)
        && matches!(facts.state, CommandState::Pending | CommandState::Accepted)
        && (facts.state == CommandState::Pending || facts.reboot_stopped)
        && !facts.runtime_bound
    {
        RestartDisposition::FencePending
    } else {
        RestartDisposition::Reject
    }
}

pub(super) fn offline_restart_eligible(draft: bool, assigned: bool, status: TicketState) -> bool {
    !draft
        && assigned
        && matches!(
            status.lifecycle(),
            TicketState::InProgress | TicketState::RecoveryQueued
        )
}

pub(super) fn repository_source_available(
    repository: &str,
    explicit_path: bool,
    registration: Option<(bool, bool)>,
    setup_owner_matches: bool,
) -> bool {
    if !super::is_local_repository(repository) || explicit_path {
        return true;
    }
    match registration {
        Some((local_source, server_runner)) => local_source && !server_runner,
        None => setup_owner_matches,
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/store/scheduler/logic/tests.rs"]
mod tests;
