//! Scheduler decisions without storage, clocks or services.
//! The Store supplies facts; this module owns the decision used in production.
use super::*;

/// Reevaluate transient waits before attempting runner/source selection.
/// Concrete errors and queued modes with their own continuation context survive.
pub(super) fn capacity_wait(status: TicketState) -> bool {
    matches!(status, TicketState::Backlog | TicketState::Ready | TicketState::WaitingCapacity
        | TicketState::WaitingSource | TicketState::WaitingSynchronization | TicketState::WaitingRunner)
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
        let cpu_slots = if self.cpus == 0 { u64::from(self.memory > 0) } else { u64::from(self.cpus) };
        (cpu_slots.min(memory_slots), self.memory, self.cpus)
    }
}

/// CPU is a bounded, continuous secondary penalty, not an eligibility gate.
/// Keep full weight for
/// 10s, then fade linearly to zero at 30s to avoid a stale-sample cliff.
/// Missing, invalid and future samples are neutral. No running work is moved.
/// Units are 0.001 percentage points, making the comparison integer-only.
pub(super) fn cpu_pressure(percent: Option<f64>, captured_ms: Option<u64>, now: u64) -> u64 {
    let Some((percent, age)) = percent.zip(captured_ms.and_then(|ms| now.checked_sub(ms))) else { return 0; };
    if !percent.is_finite() || !(0.0..=100.0).contains(&percent) { return 0; }
    let weight = 30_000u64.saturating_sub(age).min(20_000);
    ((percent * 1000.0).round() as u64) * weight / 20_000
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
pub(super) fn occupancy(slots: impl IntoIterator<Item = (RunnerId, StreamId, bool)>)
    -> BTreeMap<RunnerId, Load>
{
    let mut loads = BTreeMap::<RunnerId, Load>::new();
    for (runner, _, intent) in slots.into_iter().collect::<BTreeSet<_>>() {
        let load = loads.entry(runner).or_default();
        if intent { load.intents += 1; } else { load.chats += 1; }
    }
    loads
}

/// Projected Intent occupancy / hardware slots is authoritative. Only when
/// equal, compare working chats / slots with a bounded CPU penalty (1..1.5),
/// then hardware and stable ID. Neither external CPU nor chats can reverse
/// a lower Intent occupancy. Existing assignments are never moved here.
pub(super) fn strongest(runners: impl IntoIterator<Item = (RunnerId, Hardware, Load, u64)>) -> Option<RunnerId> {
    runners.into_iter().min_by(|(a_id, a_hardware, a_active, a_cpu), (b_id, b_hardware, b_active, b_cpu)| {
        let (a, b) = (a_hardware.power(), b_hardware.power());
        ((a_active.intents as u128 + 1) * u128::from(b.0))
            .cmp(&((b_active.intents as u128 + 1) * u128::from(a.0)))
            .then_with(|| ((a_active.chats as u128 + 1) * u128::from(b.0) * u128::from(200_000 + (*a_cpu).min(100_000)))
                .cmp(&((b_active.chats as u128 + 1) * u128::from(a.0) * u128::from(200_000 + (*b_cpu).min(100_000)))))
            .then(b.cmp(&a)).then(a_active.intents.cmp(&b_active.intents)).then(a_id.cmp(b_id))
    }).map(|(id, _, _, _)| id)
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
    if facts.baseline || facts.stopped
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
    !draft && assigned
        && matches!(status.lifecycle(), TicketState::InProgress | TicketState::RecoveryQueued)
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
mod tests {
    use super::*;

    fn strongest(runners: impl IntoIterator<Item = (RunnerId, Hardware, usize, u64)>) -> Option<RunnerId> {
        super::strongest(runners.into_iter().map(|(id, hardware, intents, cpu)|
            (id, hardware, Load { intents, chats: 0 }, cpu)))
    }

    #[test]
    fn stateless_full_implementer_capacity_replaces_previous_transient_waits() {
        for status in [TicketState::Backlog, TicketState::Ready, TicketState::WaitingCapacity,
            TicketState::WaitingSource, TicketState::WaitingSynchronization, TicketState::WaitingRunner] {
            assert!(capacity_wait(status), "{status:?}");
        }
        for status in [TicketState::SourceGitConflict, TicketState::SourceUnavailable,
            TicketState::RunnerUnavailable, TicketState::ModelProblem, TicketState::TokenLimit,
            TicketState::DiscussionQueued, TicketState::ImplementationQueued,
            TicketState::ReworkQueued, TicketState::InProgress, TicketState::Draft, TicketState::Done] {
            assert!(!capacity_wait(status), "{status:?}");
        }
    }

    #[test]
    fn stateless_runner_load_share_precedes_power_and_breaks_ties_stably() {
        let [first, second, weak] = [RunnerId::new(), RunnerId::new(), RunnerId::new()];
        let gib = 1024 * 1024 * 1024;
        let workstation = Hardware { cpus: 16, memory: 32 * gib };
        let remote = Hardware { cpus: 32, memory: 4 * gib };
        assert_eq!(strongest([(weak, remote, 0, 0), (first, workstation, 7, 0)]), Some(first));
        assert_eq!(strongest([(weak, remote, 0, 0), (first, workstation, 8, 0)]), Some(weak));
        assert_eq!(strongest([(weak, remote, 0, 0), (first, workstation, 15, 0)]), Some(weak));
        assert_eq!(strongest([(weak, remote, 3, 0), (first, workstation, 20, 0)]), Some(first));
        assert_eq!(strongest([(weak, remote, 3, 0), (first, workstation, 32, 0)]), Some(weak));
        assert_eq!(strongest([(first, workstation, 3, 0), (second, workstation, 1, 0)]), Some(second));
        assert_eq!(strongest([(second, workstation, 1, 0), (first, workstation, 1, 0)]), Some(first.min(second)));
        let unknown = Hardware::default();
        assert_eq!(strongest([(weak, unknown, 0, 0), (first, workstation, 40, 0)]), Some(first));
        assert_eq!(strongest([(first, unknown, 2, 0), (second, unknown, 1, 0)]), Some(second));
        // The MCP/source filter supplies only compatible candidates, irrespective of power.
        assert_eq!(strongest([(weak, remote, 0, 100_000)]), Some(weak));
        assert_eq!(strongest([]), None);
    }

    // Independent decision tables, not copies of the implementation predicates.
    #[test]
    fn stateless_runner_cpu_supplements_but_cannot_reverse_intent_occupancy() {
        let [busy, idle] = [RunnerId::new(), RunnerId::new()];
        let hardware = Hardware { cpus: 8, memory: 16 * 1024 * 1024 * 1024 };
        let pressure = |percent| cpu_pressure(Some(percent), Some(100_000), 100_000);
        for (high, low) in [(100.0, 0.0), (80.0, 20.0), (50.0, 49.0)] {
            let candidates = [(busy, hardware, 3, pressure(high)), (idle, hardware, 3, pressure(low))];
            assert_eq!(strongest(candidates), Some(idle));
            assert_eq!(strongest(candidates.into_iter().rev()), Some(idle));
        }
        // Even maximum external CPU cannot reverse lower Intent occupancy.
        assert_eq!(strongest([(busy, hardware, 3, 0), (idle, hardware, 4, 0)]), Some(busy));
        assert_eq!(strongest([(busy, hardware, 3, pressure(100.0)), (idle, hardware, 4, pressure(0.0))]), Some(busy));
        // Hardware capacity still matters, even at full CPU.
        let small = Hardware { cpus: 2, memory: hardware.memory };
        assert_eq!(strongest([(busy, hardware, 0, pressure(100.0)), (idle, small, 0, 0)]), Some(busy));
        // CPU is never a hard exclusion or a reason to block automatic work.
        assert_eq!(strongest([(busy, hardware, 100, pressure(100.0))]), Some(busy));
    }

    #[test]
    fn stateless_runner_cpu_sample_freshness_and_invalid_values_are_neutral() {
        let now = 100_000;
        for (age, expected) in [(0, 80_000), (10_000, 80_000), (20_000, 40_000),
            (29_999, 4), (30_000, 0), (90_000, 0)] {
            assert_eq!(cpu_pressure(Some(80.0), Some(now-age), now), expected);
        }
        for value in [None, Some(f64::NAN), Some(f64::INFINITY), Some(-1.0), Some(100.1)] {
            assert_eq!(cpu_pressure(value, Some(now), now), 0);
        }
        assert_eq!(cpu_pressure(Some(80.0), None, now), 0);
        assert_eq!(cpu_pressure(Some(80.0), Some(now+1), now), 0);
        let [first, second] = [RunnerId::new(), RunnerId::new()];
        let hardware = Hardware { cpus: 8, memory: 16 * 1024 * 1024 * 1024 };
        assert_eq!(strongest([(first, hardware, 4, cpu_pressure(None, Some(now), now)),
            (second, hardware, 2, cpu_pressure(Some(100.0), Some(1), now))]), Some(second));
    }

    #[test]
    fn stateless_runner_shared_projects_preserve_eight_to_one_distribution_without_cpu() {
        let [large, small] = [RunnerId::new(), RunnerId::new()];
        let large_hardware = Hardware { cpus: 16, memory: 32 * 1024 * 1024 * 1024 };
        let small_hardware = Hardware { cpus: 32, memory: 4 * 1024 * 1024 * 1024 };
        let live = BTreeMap::from([(large, (large_hardware, true, 0)), (small, (small_hardware, true, 0))]);
        let mut counts = BTreeMap::new();
        // Three projects successively submit 30 commands. The production selector
        // receives the same global occupancy, never a per-project reset.
        for _project in 0..3 {
            for _command in 0..30 {
                let selected = strongest_runner(vec![large, small], &live, &counts).unwrap();
                counts.entry(selected).or_insert_with(Load::default).intents += 1;
            }
        }
        assert_eq!(counts[&large].intents, 80);
        assert_eq!(counts[&small].intents, 10);
        // Existing eligibility filters remain authoritative despite CPU/capacity.
        assert_eq!(strongest_runner(vec![small], &live, &counts), Some(small));
        assert_eq!(strongest_runner(vec![], &live, &counts), None);
    }

    #[test]
    fn stateless_runner_slots_include_cross_project_starts_without_double_counting() {
        let [laptop, windows] = [RunnerId::new(), RunnerId::new()];
        let [preparing, running, other_project] = [StreamId::new(), StreamId::new(), StreamId::new()];
        // All projects supply the same stream facts. Preparation, implementation
        // and repeated continuation prompts still represent ONE execution slot.
        let slots = [(windows, preparing, true), (windows, running, true),
            (windows, other_project, true)];
        let loads = occupancy(slots);
        assert_eq!(loads[&windows], Load { intents: 3, chats: 0 });
        assert_eq!(occupancy(slots.into_iter().chain([
            (windows, preparing, true), (windows, running, true),
            (windows, running, true)])), loads);
        let gib = 1024 * 1024 * 1024;
        let live = BTreeMap::from([
            (laptop, (Hardware { cpus: 16, memory: 64 * gib }, true, 100_000)),
            (windows, (Hardware { cpus: 8, memory: 32 * gib }, true, 0))]);
        assert_eq!(strongest_runner(vec![windows, laptop], &live, &loads), Some(laptop));
        assert_eq!(strongest_runner(vec![laptop, windows], &live, &loads), Some(laptop));
        // Explicit/eligible candidates remain authoritative.
        assert_eq!(strongest_runner(vec![windows], &live, &loads), Some(windows));
    }

    #[test]
    fn stateless_runner_working_chats_are_secondary_and_idle_roots_add_no_load() {
        let [first, second] = [RunnerId::new(), RunnerId::new()];
        let hardware = Hardware { cpus: 8, memory: 32 * 1024 * 1024 * 1024 };
        let turn = StreamId::new();
        for phase in [None, Some("starting"), Some("running"), Some("finalizing")] {
            assert!(working_chat(true, phase, false));
            assert!(!working_chat(false, phase, false), "Queued is not executing");
            assert!(!working_chat(true, phase, true), "A question waits for input");
        }
        for phase in ["idle", "completed", "failed", "interrupted", "waiting_input"] {
            assert!(!working_chat(true, Some(phase), false), "{phase}");
        }
        let slots = [(first, turn, false), (first, turn, false)].into_iter()
            .filter(|_|working_chat(true, Some("running"), false));
        let working = occupancy(slots);
        assert_eq!(working[&first], Load { intents: 0, chats: 1 });
        let live = BTreeMap::from([(first, (hardware, true, 0)), (second, (hardware, true, 100_000))]);
        // An executing turn counts once, and outweighs the bounded CPU penalty.
        assert_eq!(strongest_runner(vec![first, second], &live, &working), Some(second));
        // Once the turn settles, the stored chat root alone is not supplied as
        // working load; CPU again decides equal Intent/chat occupancy.
        let idle = occupancy([(first, turn, false)].into_iter()
            .filter(|_|working_chat(true, Some("completed"), false)));
        assert_eq!(strongest_runner(vec![first, second], &live, &idle), Some(first));
        // Arbitrarily many chats must not displace primary Intent occupancy.
        let loads = BTreeMap::from([(first, Load { intents: 0, chats: 100 }),
            (second, Load { intents: 1, chats: 0 })]);
        assert_eq!(strongest_runner(vec![first, second], &live, &loads), Some(first));
    }

    #[test]
    fn stateless_restart_fences_every_command_state_and_runtime_combination() {
        for kind in [CommandKind::RunAgent, CommandKind::PrepareWorkspace, CommandKind::Checkpoint] {
            for state in [CommandState::Pending, CommandState::Accepted, CommandState::Succeeded,
                          CommandState::Failed] {
                for current_execution in [false, true] {
                    for reboot_stopped in [false, true] {
                        for runtime_bound in [false, true] {
                            let expected = match (kind, state, current_execution, reboot_stopped, runtime_bound) {
                                (CommandKind::PrepareWorkspace, CommandState::Succeeded | CommandState::Failed, ..) =>
                                    RestartDisposition::Safe,
                                (CommandKind::RunAgent | CommandKind::PrepareWorkspace, CommandState::Pending, true, _, false) |
                                (CommandKind::RunAgent, CommandState::Accepted, true, true, false) =>
                                    RestartDisposition::FencePending,
                                _ => RestartDisposition::Reject,
                            };
                            assert_eq!(restart_disposition(RestartFacts {
                                kind, state, baseline: false, stopped: false, current_execution,
                                reboot_stopped, runtime_bound,
                            }), expected, "{kind:?} {state:?} current={current_execution} reboot={reboot_stopped} bound={runtime_bound}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn stateless_verified_baselines_and_stopped_commands_need_no_pending_fence() {
        for (baseline, stopped) in [(true, false), (false, true), (true, true)] {
            assert_eq!(restart_disposition(RestartFacts {
                kind: CommandKind::RunAgent, state: CommandState::Failed,
                baseline, stopped, current_execution: false,
                reboot_stopped: false, runtime_bound: true,
            }), RestartDisposition::Safe);
        }
    }

    #[test]
    fn stateless_offline_restart_requires_assigned_active_work_not_drafts_or_finished_work() {
        for (status, active) in [
            (TicketState::Backlog, false), (TicketState::Ready, false),
            (TicketState::InProgress, true), (TicketState::RecoveryQueued, true),
            (TicketState::Done, false), (TicketState::Cancelled, false),
        ] {
            for draft in [false, true] {
                for assigned in [false, true] {
                    assert_eq!(offline_restart_eligible(draft, assigned, status),
                        active && !draft && assigned, "{status:?} draft={draft} assigned={assigned}");
                }
            }
        }
    }

    #[test]
    fn stateless_remote_runners_cannot_inherit_another_hosts_checkout() {
        for repository in ["/desktop/repo", r"C:\desktop\repo", "D:/desktop/repo", r"\\host\share\repo"] {
            for (registration, owner, expected) in [
                (Some((true, false)), false, true),
                (Some((false, false)), true, false),
                (Some((true, true)), true, false),
                (Some((false, true)), true, false),
                (None, false, false), (None, true, true),
            ] {
                assert_eq!(repository_source_available(repository, false, registration, owner),
                    expected, "{repository} {registration:?} owner={owner}");
                assert!(repository_source_available(repository, true, registration, owner));
            }
        }
        for repository in ["https://example.org/repo.git", "git@example.org:repo.git"] {
            assert!(repository_source_available(repository, false, Some((false, true)), false));
        }
    }
}
