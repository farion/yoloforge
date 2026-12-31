#[cfg(all(test, unix))]
async fn execute_inner<F, Fut>(job: &Job, report: F) -> Result<()>
where
    F: Fn(Update) -> Fut,
    Fut: std::future::Future<Output = Result<Directive, factory_protocol::client::ClientError>>,
{
    execute_inner_in(job, report, None).await
}
