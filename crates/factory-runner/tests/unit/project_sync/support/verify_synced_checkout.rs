#[cfg(test)]
fn verify_synced_checkout(path: &Path, branch: &str, head: &str) -> Result<()> {
    crate::publication::safe_checkout_filters(path)?;
    ensure!(
        git(path, &["symbolic-ref", "HEAD"])? == format!("refs/heads/{branch}")
            && tip(path, "HEAD").as_deref() == Some(head),
        "Basisbranch wurde während des Abgleichs geändert; automatische Wiederholung folgt"
    );
    // A current checkout needs no writes. Untracked files are not part of
    // the project base, and explicit repair preserves non-obstructing ones.
    ensure!(git(path, &["status", "--porcelain", "--untracked-files=no"])?.is_empty(),
        "Lokale Änderungen zuerst sichern oder committen; danach wird automatisch erneut synchronisiert");
    Ok(())
}
