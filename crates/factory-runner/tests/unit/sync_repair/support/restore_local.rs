#[cfg(test)]
fn restore_local(
    raw: &str,
    cache: &Path,
    protected_root: &Path,
    branch: &str,
    head: &str,
) -> Result<PathBuf> {
    let requested = Path::new(raw);
    ensure!(
        requested.is_absolute(),
        "Projektpfad ist nicht absolut; Projektzuordnung korrigieren"
    );
    let resolved = requested
        .canonicalize()
        .unwrap_or_else(|_| requested.to_owned());
    ensure!(
        !protected_root.starts_with(&resolved) && resolved != cache,
        "Projektpfad enthält Runner-Speicher; einen eigenen Projektordner zuordnen"
    );
    let before = inspect_local(requested)?;
    if let LocalFolder::Checkout(path) = before {
        align_selected(&path, cache, branch, head)
            .context("Vorhandenen Checkout prüfen und sicherstellen, dass der konfigurierte Basisbranch verfügbar ist")?;
        return Ok(path);
    }
    let parent = requested
        .parent()
        .context("Projektpfad hat kein übergeordnetes Verzeichnis")?;
    let name = requested
        .file_name()
        .context("Projektpfad darf kein Dateisystemwurzelverzeichnis sein")?;
    fs::create_dir_all(parent)?;
    let parent = parent.canonicalize()?;
    let path = parent.join(name);
    let stage = tempfile::Builder::new()
        .prefix(".factory-sync-repair-")
        .tempdir_in(&parent)?;
    git(stage.path(), &["init", "-b", branch])?;
    crate::publication::safe_checkout_filters(stage.path())?;
    fetch(stage.path(), cache, head)?;
    git(stage.path(), &["checkout", "-B", branch, head])?;
    verify_synced_checkout(stage.path(), branch, head)?;
    ensure!(inspect_local(&path)? == before,
        "Projektordner wurde während der Reparatur geändert. Ordner prüfen; die Reparatur wird automatisch erneut versucht");
    if before == LocalFolder::NotCheckout {
        // Back up an ordinary non-Git folder, not an inaccessible checkout.
        let backup = parent.join(format!(".factory-sync-backup-{}", RequestId::new()));
        fs::rename(&path, &backup)?;
        factory_platform::sync_dir(&parent)?;
        eprintln!(
            "Sync-Reparatur: bisheriger Projektordner gesichert: {}",
            backup.display()
        );
    }
    factory_platform::rename_noreplace(stage.path(), &path)?;
    factory_platform::sync_dir(&parent)?;
    Ok(path)
}
