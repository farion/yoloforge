#[cfg(test)]
pub async fn ensure_repository(j: &Journal, r: &mut Record, args: &Args) -> Result<()> {
    ensure_repository_with_startup(j, r, args, &Default::default()).await
}
