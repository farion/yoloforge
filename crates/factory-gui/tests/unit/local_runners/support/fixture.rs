#[cfg(test)]
pub(crate) fn fixture(id: RunnerId, server: &str) -> LocalRunner {
    LocalRunner {
        id,
        server: server.into(),
        name: crate::tr!("Lokaler Test-Runner").into(),
        removing: false,
        removed: false,
        restarting: None,
        startup: None,
        device: None,
        legacy: false,
        builtin: false,
    }
}
