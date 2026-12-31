#[cfg(test)]
pub(crate) fn integrator_log(app: &App, ticket: TicketId) -> Option<&Log> {
    app.agents
        .log
        .as_ref()
        .filter(|log| log.ticket == ticket && log.role == "integrator")
}
