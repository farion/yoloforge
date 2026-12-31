/// Deterministic paths and atomic admission make lost prompt receipts retry-safe.
#[cfg(test)]
pub fn prepare(
    workspace: &Path,
    command: CommandId,
    text: &str,
    files: &[PromptFile],
) -> Result<String> {
    prepare_inner(workspace, command, text, files, true)
}
