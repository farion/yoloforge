#[cfg(test)]
fn read(workspace: &Path, target: &str) -> Preview {
    read_request(
        workspace,
        &Request {
            target: target.into(),
            offset: None,
            version: None,
        },
    )
}
