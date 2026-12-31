#[cfg(test)]
async fn admit_prepared_prompt(
    client: &OpenCodeClient,
    journal: &Journal,
    record: &mut Record,
    prompt: &str,
) -> Result<()> {
    admit_prepared_prompt_cancellable(client, journal, record, prompt, None, None).await
}
