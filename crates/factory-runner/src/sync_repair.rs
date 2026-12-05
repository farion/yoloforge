//! Explicit operator repair: never offer local drafts as shared results.
use super::*;

fn align_selected(path: &Path, cache: &Path, branch: &str, head: &str) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    let before = tip(path, &reference).context("Lokaler Basisbranch fehlt")?;
    fetch(path, cache, head)?;
    git(path, &["update-ref", &format!("refs/yoloforge/sync-backups/{before}"), &before])?;
    let worktrees = git(path, &["worktree", "list", "--porcelain", "-z"])?;
    let mut worktree = None;
    for field in worktrees.split('\0') {
        if let Some(raw) = field.strip_prefix("worktree ") { worktree = Some(PathBuf::from(raw)); }
        if field.strip_prefix("branch ") == Some(reference.as_str()) {
            let checkout = worktree.context("Worktree des Basisbranches fehlt")?;
            // This also backs up staged/unstaged edits when HEAD already matches.
            checkout::update(&checkout, branch, &before, head)?;
            return verify_synced_checkout(&checkout, branch, head);
        }
    }
    // Preserve a user's active feature branch; only replace the shared-base ref.
    git(path, &["update-ref", &reference, head, &before])?;
    Ok(())
}

fn restore_local(raw: &str, cache: &Path, protected_root: &Path, branch: &str, head: &str) -> Result<PathBuf> {
    let requested = Path::new(raw);
    ensure!(requested.is_absolute(), "Projektpfad ist nicht absolut; Projektzuordnung korrigieren");
    let resolved = requested.canonicalize().unwrap_or_else(|_| requested.to_owned());
    ensure!(!protected_root.starts_with(&resolved) && resolved != cache,
        "Projektpfad enthält Runner-Speicher; einen eigenen Projektordner zuordnen");
    let before = inspect_local(requested)?;
    if let LocalFolder::Checkout(path) = before {
        align_selected(&path, cache, branch, head)
            .context("Vorhandenen Checkout prüfen und sicherstellen, dass der konfigurierte Basisbranch verfügbar ist")?;
        return Ok(path);
    }
    let parent = requested.parent().context("Projektpfad hat kein übergeordnetes Verzeichnis")?;
    let name = requested.file_name().context("Projektpfad darf kein Dateisystemwurzelverzeichnis sein")?;
    fs::create_dir_all(parent)?;
    let parent = parent.canonicalize()?;
    let path = parent.join(name);
    let stage = tempfile::Builder::new().prefix(".factory-sync-repair-").tempdir_in(&parent)?;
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
        eprintln!("Sync-Reparatur: bisheriger Projektordner gesichert: {}", backup.display());
    }
    factory_platform::rename_noreplace(stage.path(), &path)?;
    factory_platform::sync_dir(&parent)?;
    Ok(path)
}

pub(super) async fn apply(client: &FactoryClient, runner: RunnerId, root: &Path, reg: RegistrationId,
    project: &wire::Project, request: RequestId, head: &str, journal: &Path,
) -> Result<()> {
    let cache = repo(root, project.id);
    let present = tokio::task::block_in_place(|| -> Result<bool> {
        init(&cache, head)?;
        Ok(tip(&cache, head).is_some())
    })?;
    let bundle = if !present {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("repair.bundle");
        client.sync_bundle(runner, reg, project.id, &wire::Download { oid: head.into(), from: None }, &path).await?;
        Some((directory, path))
    } else { None };
    tokio::task::block_in_place(|| -> Result<()> {
        if let Some((_, path)) = &bundle { import(&cache, head, path)?; }
        pin_sync_commit(&cache, head)?;
        let reference = format!("refs/heads/{}", project.branch);
        let current = tip(&cache, &reference);
        let applied = tip(&cache, APPLIED);
        align_cache(&cache, &project.branch, head, current.as_deref(), applied.as_deref(), current.as_deref())?;
        let mut locals = Vec::new();
        for raw in &project.local {
            locals.push(restore_local(raw, &cache, root, &project.branch, head)
                .with_context(|| format!("Projektordner {raw:?} konnte nicht wiederhergestellt werden. Freien Speicher, Schreibrechte und Projektzuordnung prüfen; die gespeicherte Reparatur wird automatisch erneut versucht"))?);
        }
        if let Some(old) = legacy(root, project, runner, journal, client.base_url())? {
            if old != cache && !locals.contains(&old) {
                align_selected(&old, &cache, &project.branch, head).with_context(|| format!(
                    "Bisheriges Runner-Repository {} konnte nicht angeglichen werden. Basisbranch, Schreibrechte und Git-Sperren prüfen",
                    old.display()))?;
            }
        }
        Ok(())
    })?;
    client.complete_sync_repair(runner, reg, project.id,
        &wire::RepairReceipt { request_id: request, oid: head.into() }).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_leaves_a_checkout_with_broken_git_metadata_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let cache = root.join("cache");
        let head = seed(&cache).unwrap();
        let path = root.join("project");
        fs::create_dir(&path).unwrap();
        let gitfile = b"gitdir: ../missing-metadata\n";
        fs::write(path.join(".git"), gitfile).unwrap();
        fs::write(path.join("draft"), b"keep me").unwrap();

        assert!(restore_local(path.to_str().unwrap(), &cache, &cache, "main", &head).is_err());
        assert_eq!(fs::read(path.join(".git")).unwrap(), gitfile);
        assert_eq!(fs::read(path.join("draft")).unwrap(), b"keep me");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    }

    #[test]
    fn repair_restores_missing_sources_and_preserves_occupied_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let cache = root.join("cache");
        let head = seed(&cache).unwrap();
        git(&cache, &["update-ref", "refs/heads/main", &head]).unwrap();
        let path = root.join("missing");
        restore_local(path.to_str().unwrap(), &cache, &cache, "main", &head).unwrap();
        assert_eq!(tip(&path, "HEAD").as_deref(), Some(head.as_str()));
        let occupied = root.join("occupied");
        fs::create_dir(&occupied).unwrap();
        fs::write(occupied.join("private"), b"keep original bytes").unwrap();
        restore_local(occupied.to_str().unwrap(), &cache, &cache, "main", &head).unwrap();
        assert_eq!(tip(&occupied, "HEAD").as_deref(), Some(head.as_str()));
        let backup = fs::read_dir(&root).unwrap().filter_map(|entry| entry.ok().map(|e| e.path()))
            .find(|path| path.file_name().unwrap().to_string_lossy().starts_with(".factory-sync-backup-")).unwrap();
        assert_eq!(fs::read(backup.join("private")).unwrap(), b"keep original bytes");
        assert!(restore_local(root.to_str().unwrap(), &cache, &cache, "main", &head).is_err(),
            "An incorrect project mapping must never move the runner's storage");
        assert_eq!(tip(&cache, "refs/heads/main").as_deref(), Some(head.as_str()));
    }
}
