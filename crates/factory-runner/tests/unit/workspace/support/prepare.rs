#[cfg(test)]
pub fn prepare(
    journal: &Journal,
    command: &RunnerCommand,
    mapping: Option<&Path>,
    root: &Path,
) -> CommandOutput {
    prepare_with_startup(journal, command, mapping, root, || {})
}
