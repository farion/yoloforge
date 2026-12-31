#[cfg(test)]
async fn step(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    factory: Option<(&FactoryClient, RegistrationId)>,
) -> Result<AgentProgress> {
    // Keep the large native-reconciliation future off nested test stack frames.
    Box::pin(step_with_startup(
        journal,
        record,
        args,
        factory,
        &Default::default(),
        &mut None,
    ))
    .await
}
