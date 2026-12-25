#[cfg(test)]
fn execute_inner(
    spec: &WorkspaceSpec,
    expected: Option<&str>,
    steps: &mut Vec<String>,
) -> Result<()> {
    execute_saved(spec, None, expected, steps, &mut None, |_| Ok(()))
}
