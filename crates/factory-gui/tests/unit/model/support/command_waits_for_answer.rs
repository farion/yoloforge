#[cfg(test)]
pub(crate) fn command_waits_for_answer(s: &Snapshot, c: &RunnerCommand) -> bool {
    waits_for_answer(
        s,
        c,
        !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion),
    )
}
