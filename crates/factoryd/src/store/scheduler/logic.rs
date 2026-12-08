//! Scheduler decisions without storage, clocks or services.
//! The Store supplies facts; this module owns the decision used in production.
use super::*;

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
        && matches!(status.lifecycle(), TicketState::InProgress | TicketState::Blocked)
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

    // Independent decision tables, not copies of the implementation predicates.
    #[test]
    fn stateless_restart_fences_every_command_state_and_runtime_combination() {
        for kind in [CommandKind::RunAgent, CommandKind::PrepareWorkspace, CommandKind::Checkpoint] {
            for state in [CommandState::Pending, CommandState::Accepted, CommandState::Succeeded,
                          CommandState::Failed, CommandState::Cancelled] {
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
            (TicketState::InProgress, true), (TicketState::Blocked, true),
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
