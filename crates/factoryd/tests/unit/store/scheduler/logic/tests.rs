use super::*;

#[test]
fn stateless_prepared_stream_advances_on_its_own_receipt_including_retries() {
    assert!(preparation_complete(true, CommandState::Succeeded, false));
    assert!(!preparation_complete(false, CommandState::Succeeded, false));
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Failed,
    ] {
        assert!(!preparation_complete(true, state, false));
    }
    assert!(preparation_complete(false, CommandState::Succeeded, true));
    assert!(preparation_complete(false, CommandState::Failed, true));
    assert!(!preparation_complete(false, CommandState::Accepted, true));
}

fn strongest(
    runners: impl IntoIterator<Item = (RunnerId, Hardware, usize, u64)>,
) -> Option<RunnerId> {
    super::strongest(
        runners
            .into_iter()
            .map(|(id, hardware, intents, cpu)| (id, hardware, Load { intents, chats: 0 }, cpu)),
    )
}

fn strongest_with_mcps(
    runners: Vec<(RunnerId, Hardware, usize, u64)>,
    missing: &BTreeMap<RunnerId, usize>,
) -> Option<RunnerId> {
    super::strongest_with_mcps(
        runners
            .into_iter()
            .map(|(id, hardware, intents, cpu)| (id, hardware, Load { intents, chats: 9 }, cpu))
            .collect(),
        missing,
    )
}

#[test]
fn stateless_full_implementer_capacity_replaces_previous_transient_waits() {
    for status in [
        TicketState::Backlog,
        TicketState::Ready,
        TicketState::WaitingCapacity,
        TicketState::WaitingSource,
        TicketState::WaitingSynchronization,
        TicketState::WaitingRunner,
    ] {
        assert!(capacity_wait(status), "{status:?}");
    }
    for status in [
        TicketState::SourceGitConflict,
        TicketState::SourceUnavailable,
        TicketState::RunnerUnavailable,
        TicketState::ModelProblem,
        TicketState::TokenLimit,
        TicketState::DiscussionQueued,
        TicketState::ImplementationQueued,
        TicketState::ReworkQueued,
        TicketState::InProgress,
        TicketState::Draft,
        TicketState::Done,
    ] {
        assert!(!capacity_wait(status), "{status:?}");
    }
}

#[test]
fn stateless_runner_load_share_precedes_power_and_breaks_ties_stably() {
    let [first, second, weak] = [RunnerId::new(), RunnerId::new(), RunnerId::new()];
    let gib = 1024 * 1024 * 1024;
    let workstation = Hardware {
        cpus: 16,
        memory: 32 * gib,
    };
    let remote = Hardware {
        cpus: 32,
        memory: 4 * gib,
    };
    assert_eq!(
        strongest([(weak, remote, 0, 0), (first, workstation, 7, 0)]),
        Some(first)
    );
    assert_eq!(
        strongest([(weak, remote, 0, 0), (first, workstation, 8, 0)]),
        Some(weak)
    );
    assert_eq!(
        strongest([(weak, remote, 0, 0), (first, workstation, 15, 0)]),
        Some(weak)
    );
    assert_eq!(
        strongest([(weak, remote, 3, 0), (first, workstation, 20, 0)]),
        Some(first)
    );
    assert_eq!(
        strongest([(weak, remote, 3, 0), (first, workstation, 32, 0)]),
        Some(weak)
    );
    assert_eq!(
        strongest([(first, workstation, 3, 0), (second, workstation, 1, 0)]),
        Some(second)
    );
    assert_eq!(
        strongest([(second, workstation, 1, 0), (first, workstation, 1, 0)]),
        Some(first.min(second))
    );
    let unknown = Hardware::default();
    assert_eq!(
        strongest([(weak, unknown, 0, 0), (first, workstation, 40, 0)]),
        Some(first)
    );
    assert_eq!(
        strongest([(first, unknown, 2, 0), (second, unknown, 1, 0)]),
        Some(second)
    );
    // The MCP/source filter supplies only compatible candidates, irrespective of power.
    assert_eq!(strongest([(weak, remote, 0, 100_000)]), Some(weak));
    assert_eq!(strongest([]), None);
}

#[test]
fn stateless_needed_mcps_prefer_a_runner_only_while_it_has_a_free_slot() {
    let [blender, idle, other] = [RunnerId::new(), RunnerId::new(), RunnerId::new()];
    let four = Hardware {
        cpus: 4,
        memory: 8 * 1024 * 1024 * 1024,
    };
    let missing = |pairs: &[(RunnerId, usize)]| pairs.iter().copied().collect::<BTreeMap<_, _>>();
    let choose = |blender_active, idle_active, missing: &BTreeMap<_, _>| {
        strongest_with_mcps(
            vec![
                (blender, four, blender_active, 0),
                (idle, four, idle_active, 0),
            ],
            missing,
        )
    };
    let only_blender = missing(&[(blender, 0), (idle, 1)]);
    assert_eq!(choose(3, 0, &only_blender), Some(blender));
    // Full: the load decides as without MCPs, also when every runner is full.
    assert_eq!(choose(4, 0, &only_blender), Some(idle));
    assert_eq!(choose(9, 5, &only_blender), Some(idle));
    assert_eq!(choose(5, 9, &only_blender), Some(blender));
    // No difference in MCPs, or none needed: exactly the choice by load.
    assert_eq!(choose(3, 0, &BTreeMap::new()), Some(idle));
    assert_eq!(
        choose(3, 0, &missing(&[(blender, 1), (idle, 1)])),
        Some(idle)
    );
    // Partly equipped runners come before those that lack more.
    let ranked = missing(&[(blender, 0), (other, 1), (idle, 2)]);
    let three = |blender_active| {
        vec![
            (blender, four, blender_active, 0),
            (other, four, 3, 0),
            (idle, four, 0, 0),
        ]
    };
    assert_eq!(strongest_with_mcps(three(0), &ranked), Some(blender));
    assert_eq!(strongest_with_mcps(three(4), &ranked), Some(other));
    // Unknown hardware is never preferred for its MCPs, but like a runner without them never excluded.
    assert_eq!(
        strongest_with_mcps(
            vec![(blender, Hardware::default(), 0, 0), (idle, four, 0, 0)],
            &only_blender
        ),
        Some(idle)
    );
    assert_eq!(
        strongest_with_mcps(vec![(blender, Hardware::default(), 7, 0)], &only_blender),
        Some(blender)
    );
    assert_eq!(
        strongest_with_mcps(vec![(idle, four, 9, 0)], &only_blender),
        Some(idle)
    );
    assert_eq!(strongest_with_mcps(vec![], &only_blender), None);
}

// Independent decision tables, not copies of the implementation predicates.
#[test]
fn stateless_runner_cpu_supplements_but_cannot_reverse_intent_occupancy() {
    let [busy, idle] = [RunnerId::new(), RunnerId::new()];
    let hardware = Hardware {
        cpus: 8,
        memory: 16 * 1024 * 1024 * 1024,
    };
    let pressure = |percent| cpu_pressure(Some(percent), Some(100_000), 100_000);
    for (high, low) in [(100.0, 0.0), (80.0, 20.0), (50.0, 49.0)] {
        let candidates = [
            (busy, hardware, 3, pressure(high)),
            (idle, hardware, 3, pressure(low)),
        ];
        assert_eq!(strongest(candidates), Some(idle));
        assert_eq!(strongest(candidates.into_iter().rev()), Some(idle));
    }
    // Even maximum external CPU cannot reverse lower Intent occupancy.
    assert_eq!(
        strongest([(busy, hardware, 3, 0), (idle, hardware, 4, 0)]),
        Some(busy)
    );
    assert_eq!(
        strongest([
            (busy, hardware, 3, pressure(100.0)),
            (idle, hardware, 4, pressure(0.0))
        ]),
        Some(busy)
    );
    // Hardware capacity still matters, even at full CPU.
    let small = Hardware {
        cpus: 2,
        memory: hardware.memory,
    };
    assert_eq!(
        strongest([(busy, hardware, 0, pressure(100.0)), (idle, small, 0, 0)]),
        Some(busy)
    );
    // CPU is never a hard exclusion or a reason to block automatic work.
    assert_eq!(
        strongest([(busy, hardware, 100, pressure(100.0))]),
        Some(busy)
    );
}

#[test]
fn stateless_runner_cpu_sample_freshness_and_invalid_values_are_neutral() {
    let now = 1_000_000;
    for (age, expected) in [
        (0, 80_000),
        (60_000, 80_000),
        (120_000, 40_000),
        (179_999, 0),
        (180_000, 0),
        (300_000, 0),
    ] {
        assert_eq!(cpu_pressure(Some(80.0), Some(now - age), now), expected);
    }
    for value in [
        None,
        Some(f64::NAN),
        Some(f64::INFINITY),
        Some(-1.0),
        Some(100.1),
    ] {
        assert_eq!(cpu_pressure(value, Some(now), now), 0);
    }
    assert_eq!(cpu_pressure(Some(80.0), None, now), 0);
    assert_eq!(cpu_pressure(Some(80.0), Some(now + 1), now), 0);
    let [first, second] = [RunnerId::new(), RunnerId::new()];
    let hardware = Hardware {
        cpus: 8,
        memory: 16 * 1024 * 1024 * 1024,
    };
    assert_eq!(
        strongest([
            (first, hardware, 4, cpu_pressure(None, Some(now), now)),
            (second, hardware, 2, cpu_pressure(Some(100.0), Some(1), now))
        ]),
        Some(second)
    );
}

#[test]
fn stateless_runner_shared_projects_preserve_eight_to_one_distribution_without_cpu() {
    let [large, small] = [RunnerId::new(), RunnerId::new()];
    let large_hardware = Hardware {
        cpus: 16,
        memory: 32 * 1024 * 1024 * 1024,
    };
    let small_hardware = Hardware {
        cpus: 32,
        memory: 4 * 1024 * 1024 * 1024,
    };
    let live = BTreeMap::from([
        (large, (large_hardware, true, 0)),
        (small, (small_hardware, true, 0)),
    ]);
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
    let slots = [
        (windows, preparing, true),
        (windows, running, true),
        (windows, other_project, true),
    ];
    let loads = occupancy(slots);
    assert_eq!(
        loads[&windows],
        Load {
            intents: 3,
            chats: 0
        }
    );
    assert_eq!(
        occupancy(slots.into_iter().chain([
            (windows, preparing, true),
            (windows, running, true),
            (windows, running, true)
        ])),
        loads
    );
    let gib = 1024 * 1024 * 1024;
    let live = BTreeMap::from([
        (
            laptop,
            (
                Hardware {
                    cpus: 16,
                    memory: 64 * gib,
                },
                true,
                100_000,
            ),
        ),
        (
            windows,
            (
                Hardware {
                    cpus: 8,
                    memory: 32 * gib,
                },
                true,
                0,
            ),
        ),
    ]);
    assert_eq!(
        strongest_runner(vec![windows, laptop], &live, &loads),
        Some(laptop)
    );
    assert_eq!(
        strongest_runner(vec![laptop, windows], &live, &loads),
        Some(laptop)
    );
    // Explicit/eligible candidates remain authoritative.
    assert_eq!(
        strongest_runner(vec![windows], &live, &loads),
        Some(windows)
    );
}

#[test]
fn stateless_runner_working_chats_are_secondary_and_idle_roots_add_no_load() {
    let [first, second] = [RunnerId::new(), RunnerId::new()];
    let hardware = Hardware {
        cpus: 8,
        memory: 32 * 1024 * 1024 * 1024,
    };
    let turn = StreamId::new();
    for phase in [None, Some("starting"), Some("running"), Some("finalizing")] {
        assert!(working_chat(true, phase, false));
        assert!(
            !working_chat(false, phase, false),
            "Queued is not executing"
        );
        assert!(
            !working_chat(true, phase, true),
            "A question waits for input"
        );
    }
    for phase in [
        "idle",
        "completed",
        "failed",
        "interrupted",
        "waiting_input",
    ] {
        assert!(!working_chat(true, Some(phase), false), "{phase}");
    }
    let slots = [(first, turn, false), (first, turn, false)]
        .into_iter()
        .filter(|_| working_chat(true, Some("running"), false));
    let working = occupancy(slots);
    assert_eq!(
        working[&first],
        Load {
            intents: 0,
            chats: 1
        }
    );
    let live = BTreeMap::from([
        (first, (hardware, true, 0)),
        (second, (hardware, true, 100_000)),
    ]);
    // An executing turn counts once, and outweighs the bounded CPU penalty.
    assert_eq!(
        strongest_runner(vec![first, second], &live, &working),
        Some(second)
    );
    // Once the turn settles, the stored chat root alone is not supplied as
    // working load; CPU again decides equal Intent/chat occupancy.
    let idle = occupancy(
        [(first, turn, false)]
            .into_iter()
            .filter(|_| working_chat(true, Some("completed"), false)),
    );
    assert_eq!(
        strongest_runner(vec![first, second], &live, &idle),
        Some(first)
    );
    // Arbitrarily many chats must not displace primary Intent occupancy.
    let loads = BTreeMap::from([
        (
            first,
            Load {
                intents: 0,
                chats: 100,
            },
        ),
        (
            second,
            Load {
                intents: 1,
                chats: 0,
            },
        ),
    ]);
    assert_eq!(
        strongest_runner(vec![first, second], &live, &loads),
        Some(first)
    );
}

#[test]
fn stateless_restart_fences_every_command_state_and_runtime_combination() {
    for kind in [
        CommandKind::RunAgent,
        CommandKind::PrepareWorkspace,
        CommandKind::Checkpoint,
    ] {
        for state in [
            CommandState::Pending,
            CommandState::Accepted,
            CommandState::Succeeded,
            CommandState::Failed,
        ] {
            for current_execution in [false, true] {
                for reboot_stopped in [false, true] {
                    for runtime_bound in [false, true] {
                        let expected = match (
                            kind,
                            state,
                            current_execution,
                            reboot_stopped,
                            runtime_bound,
                        ) {
                            (
                                CommandKind::PrepareWorkspace,
                                CommandState::Succeeded | CommandState::Failed,
                                ..,
                            ) => RestartDisposition::Safe,
                            (
                                CommandKind::RunAgent | CommandKind::PrepareWorkspace,
                                CommandState::Pending,
                                true,
                                _,
                                false,
                            )
                            | (CommandKind::RunAgent, CommandState::Accepted, true, true, false) => {
                                RestartDisposition::FencePending
                            }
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
        assert_eq!(
            restart_disposition(RestartFacts {
                kind: CommandKind::RunAgent,
                state: CommandState::Failed,
                baseline,
                stopped,
                current_execution: false,
                reboot_stopped: false,
                runtime_bound: true,
            }),
            RestartDisposition::Safe
        );
    }
}

#[test]
fn stateless_offline_restart_requires_assigned_active_work_not_drafts_or_finished_work() {
    for (status, active) in [
        (TicketState::Backlog, false),
        (TicketState::Ready, false),
        (TicketState::InProgress, true),
        (TicketState::RecoveryQueued, true),
        (TicketState::Done, false),
        (TicketState::Cancelled, false),
    ] {
        for draft in [false, true] {
            for assigned in [false, true] {
                assert_eq!(
                    offline_restart_eligible(draft, assigned, status),
                    active && !draft && assigned,
                    "{status:?} draft={draft} assigned={assigned}"
                );
            }
        }
    }
}

#[test]
fn stateless_remote_runners_cannot_inherit_another_hosts_checkout() {
    for repository in [
        "/desktop/repo",
        r"C:\desktop\repo",
        "D:/desktop/repo",
        r"\\host\share\repo",
    ] {
        for (registration, owner, expected) in [
            (Some((true, false)), false, true),
            (Some((false, false)), true, false),
            (Some((true, true)), true, false),
            (Some((false, true)), true, false),
            (None, false, false),
            (None, true, true),
        ] {
            assert_eq!(
                repository_source_available(repository, false, registration, owner),
                expected,
                "{repository} {registration:?} owner={owner}"
            );
            assert!(repository_source_available(
                repository,
                true,
                registration,
                owner
            ));
        }
    }
    for repository in ["https://example.org/repo.git", "git@example.org:repo.git"] {
        assert!(repository_source_available(
            repository,
            false,
            Some((false, true)),
            false
        ));
    }
}
