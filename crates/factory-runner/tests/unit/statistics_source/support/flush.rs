#[cfg(test)]
pub(crate) async fn flush(
    factory: &FactoryClient,
    client: &OpenCodeClient,
    journal: &Journal,
    command: &RunnerCommand,
    registration: RegistrationId,
    session: &str,
    parent: Option<&str>,
    mut after: u64,
) -> Result<u64> {
    loop {
        let page = client.statistics_page(session, after).await?;
        if !page.events.is_empty() {
            let (events, summaries) = journal.measure_statistics(command, &page.events)?;
            drop(page.events);
            anyhow::ensure!(
                factory
                    .report_native_statistics(
                        command,
                        registration,
                        &ReportNativeStatistics {
                            ownership_epoch: command.ownership_epoch,
                            session_id: session.to_owned(),
                            parent_session_id: parent.map(str::to_owned),
                            observed_unix_ms: page.observed_unix_ms,
                            active_unix_ms: page.active_unix_ms,
                            events,
                            summaries,
                        }
                    )
                    .await?,
                "Native statistics receipt missing"
            );
        }
        after = page.after;
        if !page.more {
            return Ok(after);
        }
    }
}
