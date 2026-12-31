#[cfg(test)]
async fn sync_checkout(
    client: &FactoryClient,
    copy: &crate::persistence::LocalCopy,
    report: &mut project_sync::TargetReport,
    sender: &Sender,
    state: project_sync::CheckoutState,
    desktop: Option<RequestId>,
) -> anyhow::Result<bool> {
    sync_checkout_with_quiet(
        client,
        copy,
        report,
        sender,
        state,
        desktop,
        &mut crate::personal_checkout::QuietPeriod::default(),
        true,
    )
    .await
}
