use crate::{workspace::{git, git_bulk, git_checkout_root, git_env, git_network, git_path, CheckoutProbeFailure}, Args};
use anyhow::{Context, Result, ensure};
use factory_core::*;
use factory_protocol::{client::FactoryClient, project_sync as wire};
use sha2::{Digest, Sha256};
use std::{fs, path::{Path, PathBuf}};

#[cfg(test)]
#[path = "runner_checkout_tests.rs"]
mod runner_checkout_tests;

// Only the legacy checkout-repair fixtures exercise this backup implementation.
#[cfg(test)]
#[path = "sync_checkout.rs"]
mod checkout;
#[path = "sync_repair.rs"]
mod repair;

pub(crate) fn repo(root: &Path, id: ProjectId) -> PathBuf {
    root.join(".project-sync").join(id.to_string())
}

/// Fetch only a missing Runner base. Personal checkouts and project publication
/// are not part of Chat provisioning. Existing main work never gets refreshed.
pub(crate) async fn ensure_chat_repository(client: &FactoryClient, reg: RegistrationId,
    journal: &crate::journal::Journal, command: &RunnerCommand, root: &Path,
) -> Result<()> {
    let spec = command.workspace_spec.as_ref().context("Chat project identity missing")?;
    let reference = format!("refs/heads/{}", spec.base_branch);
    let available = tokio::task::block_in_place(|| -> Result<bool> {
        fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        if root.join(".project-main").join(spec.project_id.to_string()).try_exists()? {
            crate::workspace::chat_workspace(journal, command, &root)?;
            return Ok(true);
        }
        if tip(&repo(&root, spec.project_id), &reference).is_some() { return Ok(true); }
        let legacy = crate::journal::Journal::repository_binding(&journal.db,
            &root.join(".repositories").join(spec.project_id.to_string()))?;
        Ok(legacy.is_some_and(|plan| plan.ready))
    })?;
    if available { return Ok(()); }
    let head = client.sync_projects(command.runner_id, reg).await?.into_iter()
        .find(|project| project.id == spec.project_id).and_then(|project| project.state.head)
        .context("Runner-Projektrepository fehlt und Factory-Projektstand ist noch nicht verfügbar; Projektsynchronisierung prüfen")?;
    let cache = tokio::task::block_in_place(|| -> Result<PathBuf> {
        let cache = repo(&root.canonicalize()?, spec.project_id);
        init(&cache, &head)?;
        git(&cache, &["check-ref-format", &reference])?;
        Ok(cache)
    })?;
    fetch_integration_commit(client, command.runner_id, reg, command, &cache, &head, None).await?;
    tokio::task::block_in_place(|| -> Result<()> {
        // A concurrent background sync may already have populated main.
        if tip(&cache, &reference).is_none() {
            let created = git(&cache, &["update-ref", &reference, &head, &"0".repeat(head.len())]);
            if created.is_err() && tip(&cache, &reference).is_none() { created?; }
        }
        Ok(())
    })
}

const APPLIED: &str = "refs/factory/synced-base";

pub(crate) fn init(path: &Path, oid: &str) -> Result<()> {
    fs::create_dir_all(path)?;
    ensure!(fs::canonicalize(path)? == path, "Factory sync repository path changed");
    if !path.join("HEAD").is_file() {
        ensure!(fs::read_dir(path)?.next().is_none(), "Factory sync path is occupied");
        git(path, &["init", "--bare", if oid.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" }])?;
    }
    ensure!(git(path, &["rev-parse", "--is-bare-repository"])? == "true", "Factory sync repository is not bare");
    Ok(())
}

pub(crate) fn tip(path: &Path, reference: &str) -> Option<String> {
    git(path, &["rev-parse", "--verify", &format!("{reference}^{{commit}}")]).ok().filter(|oid| valid_git_oid(oid))
}

pub(crate) fn fetch(path: &Path, source: &Path, spec: &str) -> Result<()> {
    let mut args = vec!["-c", "protocol.file.allow=always", "fetch"];
    // Local transport does not propagate command-line config to upload-pack.
    // Its pack-objects child must also be able to read long Windows object paths.
    #[cfg(windows)]
    args.push("--upload-pack=git -c core.longpaths=true upload-pack");
    let source = git_path(source)?;
    args.extend(["--no-tags", "--no-write-fetch-head", "--", source.as_ref(), spec]);
    git_bulk(path, &args)?;
    Ok(())
}

pub(crate) fn bundle(path: &Path, oid: &str, base: Option<&str>) -> Result<(tempfile::TempDir, PathBuf)> {
    // The receiver's head can diverge from a reviewed snapshot. Its common
    // ancestor is still present on the receiver and is a valid prerequisite.
    // Resolve before exporting: the isolated export only contains oid's history.
    let prerequisite = base.and_then(|base|
        git(path, &["merge-base", base, oid]).ok()).filter(|base| base != oid);
    let reference = format!("refs/factory/offers/{oid}");
    let tmp = tempfile::tempdir()?;
    let root = fs::canonicalize(tmp.path())?;
    init(&root, oid)?;
    fetch(&root, path, &format!("{oid}:{reference}"))?;
    let pack = root.join("base.bundle");
    let filename = git_path(&pack)?;
    let mut args = vec!["bundle", "create", filename.as_ref(), &reference];
    let exclude;
    if let Some(base) = prerequisite.as_deref() {
        exclude = format!("^{base}");
        args.push(&exclude);
    }
    git_bulk(&root, &args)?;
    Ok((tmp, pack))
}

pub(crate) fn import(path: &Path, oid: &str, bundle: &Path) -> Result<()> {
    let name = git_path(bundle)?;
    ensure!(git(path, &["bundle", "list-heads", &name])? == format!("{oid} refs/factory/commits/{oid}"), "Unexpected project bundle tip");
    git_bulk(path, &["-c", "fetch.fsckObjects=true", "bundle", "unbundle", &name])?;
    ensure!(tip(path, oid).as_deref() == Some(oid), "Expected project commit missing");
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum LocalFolder {
    Missing,
    NotCheckout,
    Checkout(PathBuf),
}

fn inspect_local(path: &Path) -> Result<LocalFolder> {
    // Trailing separators and `.` must not make symlink_metadata follow a link.
    let path: PathBuf = path.components().collect();
    ensure!(path.is_absolute(), "Projektpfad ist nicht absolut. In der Projektzuordnung einen absoluten Pfad auf dem Runner wählen");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(LocalFolder::Missing),
        Err(error) => return Err(error).context("Projektordner kann nicht gelesen werden. Zugriff für das Runner-Konto und Verfügbarkeit des Laufwerks prüfen"),
    };
    ensure!(metadata.is_dir(), "Projektpfad ist kein Verzeichnis oder ist ein Link. In der Projektzuordnung den tatsächlichen Checkout-Ordner wählen");
    let path = fs::canonicalize(path)
        .context("Projektpfad kann nicht aufgelöst werden. Ordner und Zugriff für das Runner-Konto prüfen")?;
    let top = match git_checkout_root(&path) {
        Ok(top) => top,
        Err(error) if error.downcast_ref::<CheckoutProbeFailure>() == Some(&CheckoutProbeFailure::NotRepository) => {
            // A broken .git directory or gitfile is not an ordinary non-Git folder.
            return match fs::symlink_metadata(path.join(".git")) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(LocalFolder::NotCheckout),
                _ => anyhow::bail!("Der vorhandene Git-Checkout kann nicht gelesen werden. .git, Worktree-Zuordnung und Berechtigungen prüfen; der Ordner bleibt unverändert"),
            };
        }
        Err(error) if error.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {
            return Err(error).context("Git konnte nicht gestartet werden. Git auf dem Runner installieren und den PATH des Runner-Kontos prüfen");
        }
        Err(error) if error.is::<CheckoutProbeFailure>() => return Err(error),
        Err(error) => return Err(error).context(CheckoutProbeFailure::Unknown),
    };
    let top = fs::canonicalize(top).context("Git meldet einen nicht zugänglichen Checkout-Pfad. Projektzuordnung und Zugriff für das Runner-Konto prüfen")?;
    ensure!(top == path, "Projektordner liegt unterhalb des Git-Checkouts {}. In der Projektzuordnung den Checkout-Hauptordner wählen", top.display());
    Ok(LocalFolder::Checkout(path))
}

pub(crate) fn local_path(raw: &str) -> Result<PathBuf> {
    let path = Path::new(raw);
    let result = match inspect_local(path) {
        Ok(LocalFolder::Checkout(path)) => return Ok(path),
        Ok(LocalFolder::NotCheckout) => Err(CheckoutProbeFailure::NotRepository.into()),
        Ok(LocalFolder::Missing) => Err(anyhow::anyhow!("Ordner fehlt auf dem Runner. Ordner wiederherstellen oder den tatsächlichen Checkout-Ordner zuordnen")),
        Err(error) => Err(error),
    };
    result.with_context(|| format!("Projektordner {}", path.display()))
}

#[cfg(test)]
fn verify_synced_checkout(path: &Path, branch: &str, head: &str) -> Result<()> {
    crate::publication::safe_checkout_filters(path)?;
    ensure!(git(path, &["symbolic-ref", "HEAD"])? == format!("refs/heads/{branch}")
        && tip(path, "HEAD").as_deref() == Some(head),
        "Basisbranch wurde während des Abgleichs geändert; automatische Wiederholung folgt");
    // A current checkout needs no writes. Untracked files are not part of
    // the project base, and explicit repair preserves non-obstructing ones.
    ensure!(git(path, &["status", "--porcelain", "--untracked-files=no"])?.is_empty(),
        "Lokale Änderungen zuerst sichern oder committen; danach wird automatisch erneut synchronisiert");
    Ok(())
}

fn verify_personal_path(raw: &str, base: &str, workspace_root: &Path) -> Result<()> {
    ensure!(Path::new(raw).is_absolute() && valid_git_oid(base), "Invalid checkout verification request");
    let path = local_path(raw)?;
    ensure!(path == Path::new(raw), "Use the canonical checkout path");
    let common = crate::workspace::common_dir(&path)?;
    ensure!(!path.starts_with(workspace_root) && !common.starts_with(workspace_root),
        "Runner-managed repositories cannot be registered as personal workspaces");
    git_env(&path, &["merge-base", base, "HEAD"], &[("GIT_NO_REPLACE_OBJECTS", "1")])
        .context("Arbeitskopie gehört nicht zum bestätigten Factory-Stand")?;
    Ok(())
}

pub(crate) async fn check_personal_path(client: &FactoryClient, args: &Args, reg: RegistrationId) {
    let Ok(Some(work)) = client.checkout_verification(args.id, reg).await else { return; };
    let request = work.request;
    let Some(root) = args.workspace_root.clone() else { return; };
    let verified = crate::lifecycle::spawn_blocking(move || verify_personal_path(&work.path, &work.base, &root))
        .await.is_ok_and(|result| result.is_ok());
    let _ = client.finish_checkout_verification(args.id, reg, &wire::CheckoutVerificationResult { request, verified }).await;
}

#[cfg(test)]
fn align(path: &Path, cache: &Path, branch: &str, oid: &str, replaced: Option<&str>) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    let before = tip(path, &reference).context("Zielbranch fehlt; Branch im Projektordner anlegen und erneut synchronisieren")?;
    if before != oid { fetch(path, cache, oid)?; }
    let forward = before == oid || git(path, &["merge-base", "--is-ancestor", &before, oid]).is_ok();
    ensure!(forward || replaced == Some(before.as_str()),
        "Zielbranch {branch} weicht vom gemeinsamen Projektstand ab. Git-Konflikte auflösen und den Merge committen; Factory synchronisiert danach automatisch erneut");
    // A bare legacy/cache repository may have main checked out in a linked
    // worktree. Updating just its ref would leave that checkout's index stale.
    let worktrees = git(path, &["worktree", "list", "--porcelain", "-z"])?;
    let mut worktree = None;
    let mut checkout = None;
    for field in worktrees.split('\0') {
        if let Some(raw) = field.strip_prefix("worktree ") { worktree = Some(PathBuf::from(raw)); }
        if field.strip_prefix("branch ") == Some(reference.as_str()) { checkout = worktree.clone(); }
    }
    if let Some(path) = checkout.as_deref() {
        if before == oid { return verify_synced_checkout(path, branch, oid); }
        crate::publication::safe_checkout_filters(path)?;
        crate::publication::unchanged_target(path, branch, &before)
            .context("Lokale Änderungen zuerst sichern oder committen; danach wird automatisch erneut synchronisiert")?;
        if forward {
            git(path, &["-c", "merge.autoStash=false", "-c", "submodule.recurse=false", "merge", "--ff-only", "--no-overwrite-ignore", oid])?;
        } else {
            git(path, &["update-ref", &format!("refs/yoloforge/sync-backups/{before}"), &before])?;
            crate::publication::unchanged_target(path, branch, &before)?;
            ensure!(git(path, &["ls-files", "--others", "--ignored", "--exclude-standard"])?.is_empty(),
                "Ignorierte Dateien vorhanden; lokalen Branch manuell angleichen");
            git(path, &["read-tree", "-m", "-u", &before, oid])?;
            git(path, &["update-ref", "-m", "Factory: gewählten Projektstand übernehmen", &reference, oid, &before])?;
        }
        return verify_synced_checkout(path, branch, oid);
    }
    if before == oid { return Ok(()); }
    // Do not switch a user's active feature branch. Its main ref can be
    // advanced safely only when no worktree currently has it checked out.
    if !forward {
        git(path, &["update-ref", &format!("refs/yoloforge/sync-backups/{before}"), &before])?;
    }
    git(path, &["update-ref", "-m", "Factory project sync", &reference, oid, &before])?;
    ensure!(tip(path, &reference).as_deref() == Some(oid), "Zielbranch wurde während des Sync erneut geändert; automatische Wiederholung folgt");
    Ok(())
}

fn pin_sync_commit(cache: &Path, head: &str) -> Result<()> {
    // Workspace preparation resolves the confirmed commit through this ref.
    // Both ordinary sync and explicit repair must have it before reporting ready.
    let reference = format!("refs/factory/commits/{head}");
    if git(cache, &["rev-parse", "--verify", &reference]).ok().as_deref() != Some(head) {
        git(cache, &["update-ref", &reference, head]).with_context(|| format!(
            "Bestätigten Commit konnte der Runner nicht im Git-Cache {} sichern. Schreibrechte, freien Speicher und Git-Sperren prüfen; der Abgleich wird automatisch wiederholt",
            cache.display()))?;
    }
    Ok(())
}

fn align_cache(cache: &Path, branch: &str, head: &str, current: Option<&str>, applied: Option<&str>,
    replaced: Option<&str>,
) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    // A user may attach a durable Chat checkout to main after provisioning.
    // Advancing its shared ref would silently change HEAD without its index or
    // files. Only the checkout pipeline may fast-forward that working copy.
    let checked_out=cache_branch_checked_out(cache,&reference)?;
    if let Some(before) = current.filter(|before| *before != head) {
        ensure!(git(cache, &["merge-base", "--is-ancestor", before, head]).is_ok() || replaced == Some(before),
            "Runner-main ist noch nicht im gemeinsamen Projektstand enthalten. Git-Konflikte zusammenführen und committen; der Sync wird automatisch wiederholt");
        // Retain displaced tips in the canonical immutable commit namespace.
        // Normal sync already pinned them there; do not write duplicate backup
        // refs on every retry. A concurrent publication is guarded by the CAS below.
        pin_sync_commit(cache, before)?;
    }
    if current != Some(head) || applied != Some(head) {
        let old = current.map(str::to_owned).unwrap_or_else(|| "0".repeat(head.len()));
        let parent = applied.map(str::to_owned).unwrap_or_else(|| "0".repeat(head.len()));
        let txn = if checked_out {format!("update {APPLIED} {head} {parent}\n")}
            else {format!("update {reference} {head} {old}\nupdate {APPLIED} {head} {parent}\n")};
        crate::workspace::git_input(cache, &["update-ref", "--stdin"], txn.as_bytes())
            .with_context(|| format!("Basisbranch {branch} im Runner-Git-Cache {} konnte nicht aktualisiert werden. Laufende Git-Operationen und Schreibrechte prüfen; der Abgleich wird automatisch wiederholt", cache.display()))?;
    }
    ensure!(checked_out || tip(cache, &reference).as_deref() == Some(head), "Runner-main wurde gleichzeitig geändert; automatische Wiederholung folgt");
    Ok(())
}

fn cache_branch_checked_out(cache: &Path, reference: &str) -> Result<bool> {
    Ok(git(cache,&["worktree","list","--porcelain","-z"])?.split('\0')
        .any(|field|field.strip_prefix("branch ")==Some(reference)))
}

async fn report_failure(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    project: ProjectId, error: &anyhow::Error,
) -> Result<()> {
    // Fetch the current generation: an offer may have advanced the server
    // since this pass began. Stale success acknowledgements remain fenced.
    let spec = client.sync_projects(runner, reg).await?.into_iter().find(|p| p.id == project)
        .context("Projekt für Sync-Fehlermeldung nicht gefunden")?;
    let mut reason = if error.downcast_ref::<factory_protocol::client::ClientError>().is_some() {
        format!("Factory-Sync: {error:#}. Warte auf Wiederverbindung oder Projektänderung.")
    } else {
        format!("{error:#}")
    };
    if reason.len() > 12_000 {
        let mut end = 12_000;
        while !reason.is_char_boundary(end) { end -= 1; }
        reason.truncate(end);
    }
    client.sync_ack(runner, project, &wire::Input {
        registration: reg, source: String::new(), oid: spec.state.head.unwrap_or_default(), error: Some(reason),
    }).await?;
    Ok(())
}

pub(crate) async fn report_worker_failure(client: &FactoryClient, args: &Args, reg: RegistrationId,
    error: &anyhow::Error,
) {
    let Ok(projects)=client.sync_projects(args.id,reg).await else { return; };
    for spec in projects {
        let reason=format!("Projekt-Sync fehlgeschlagen: {error:#}");
        let input=wire::Input {registration:reg,source:String::new(),
            oid:spec.state.head.unwrap_or_default(),error:Some(reason.chars().take(4000).collect())};
        if let Err(report)=client.sync_ack(args.id,spec.id,&input).await {
            eprintln!("Projekt-Sync {}: Blocker konnte nicht gemeldet werden: {report}",spec.id);
        }
    }
}

async fn project(client: &FactoryClient, runner: RunnerId, root: &Path, reg: RegistrationId, p: wire::Project, journal: &Path) -> Result<()> {
    let id = p.id;
    let result = project_inner(client, runner, root, reg, p, journal).await;
    if let Err(error) = &result {
        if let Err(report) = report_failure(client, runner, reg, id, error).await {
            eprintln!("Projekt-Sync {id}: Blocker konnte nicht gemeldet werden: {report:#}");
        }
    }
    result
}

/// A runner-private main is not proof of a Factory-wide publication.
pub(crate) async fn confirm_publication(client: &FactoryClient, args: &Args, reg: RegistrationId,
    journal: &crate::journal::Journal, record: &crate::journal::Record,
) -> Result<()> {
    let Some(spec) = record.command.workspace_spec.as_ref()
        .filter(|spec| spec.setup.as_ref().is_some_and(|setup| managed_repository(&setup.repository_source)))
    else { return Ok(()); };
    let root = fs::canonicalize(args.workspace_root.as_deref().context("Workspace root missing")?)?;
    let (source, commit) = tokio::task::block_in_place(|| crate::publication::publication_sync_source(journal, record.command.id))?;
    confirm_commit(client, args.id, &root, reg, spec.project_id, &commit, Some(&source), journal.path()).await
}

fn integration_bundle_base<'a>(repo: &Path, head: Option<&'a str>, pinned: &'a str) -> &'a str {
    head.filter(|head| tip(repo, head).is_some()).unwrap_or(pinned)
}

pub(crate) async fn submit_reviewed(client: &FactoryClient, args: &Args, reg: RegistrationId,
    journal: &crate::journal::Journal, record: &crate::journal::Record) -> Result<Option<wire::Integration>> {
    let Some(spec) = record.command.workspace_spec.as_ref() else { return Ok(None); };
    let project = client.sync_projects(args.id, reg).await?.into_iter().find(|p| p.id == spec.project_id && p.authoritative)
        .context("Bestätigter Factory-Stand fehlt; die Projektquelle in Sync klären")?;
    let (input, _dir, path) = tokio::task::block_in_place(|| -> Result<_> {
        let candidate = crate::publication::integration_candidate(journal, record, args)?;
        // A new Factory head need not have reached this runner yet. The
        // command's pinned base is already shared; do not resend all history
        // merely because background main-sync has not downloaded the new head.
        let shared = integration_bundle_base(&candidate.repository, project.state.head.as_deref(), &candidate.shared_base);
        let (dir, path) = bundle(&candidate.repository, &candidate.oid, Some(shared))?;
        Ok((wire::IntentSubmission { oid: candidate.oid, command: record.command.id,
            epoch: record.command.ownership_epoch, base: candidate.resolution_base }, dir, path))
    })?;
    Ok(Some(client.submit_integration(&format!("/v1/runners/{}/sync/{}/integrate", args.id, spec.project_id),
        Some(reg), &input, &path).await?))
}

pub(crate) async fn fetch_personal_candidate(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    command: &RunnerCommand, worktree: &Path) -> Result<()> {
    let Some((_, base, source)) = personal_merger(command) else { return Ok(()); };
    let repo = tokio::task::block_in_place(|| crate::workspace::common_dir(worktree))?;
    fetch_integration_commit(client,runner,reg,command,&repo,base,None).await?;
    fetch_integration_commit(client, runner, reg, command, &repo, source, Some(base)).await
}

pub(crate) async fn fetch_integration_commit(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    command: &RunnerCommand, repo: &Path, oid: &str, from: Option<&str>) -> Result<()> {
    let project = command.workspace_spec.as_ref().context("Integration workspace missing")?.project_id;
    if tokio::task::block_in_place(|| tip(repo, oid).is_none()) {
        let dir = tempfile::tempdir()?;
        let bundle = dir.path().join("submission.bundle");
        client.sync_bundle(runner, reg, project, &wire::Download { oid: oid.into(), from: from.map(str::to_owned) }, &bundle).await?;
        tokio::task::block_in_place(|| import(repo, oid, &bundle))?;
    }
    tokio::task::block_in_place(|| pin_sync_commit(repo, oid))
}

/// Prepare the immutable command base, not the latest background-sync head.
/// Only adds objects and an OID ref to the private cache; never moves a branch,
/// marks a personal checkout synchronized, or changes an existing worktree.
pub(crate) async fn fetch_workspace_base(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    command: &RunnerCommand, root: &Path,
) -> Result<()> {
    let Some((project, oid)) = workspace_base(command) else { return Ok(()); };
    let cache = repo(root, project);
    tokio::task::block_in_place(|| init(&cache, oid))?;
    fetch_integration_commit(client, runner, reg, command, &cache, oid, None).await
}

fn workspace_base(command: &RunnerCommand) -> Option<(ProjectId, &str)> {
    if command.kind != CommandKind::PrepareWorkspace { return None; }
    let spec = command.workspace_spec.as_ref()?;
    if spec.checkpoint.is_some() || spec.branch == factory_protocol::releases::AGENT_WORKSPACE {
        return None;
    }
    let oid = sync_commit(&spec.setup.as_ref()?.repository_source)?;
    Some((spec.project_id, oid))
}

async fn confirm_commit(client: &FactoryClient, runner: RunnerId, root: &Path,
    reg: RegistrationId, id: ProjectId, commit: &str, source: Option<&Path>, journal: &Path,
) -> Result<()> {
    let mut project_spec = client.sync_projects(runner, reg).await?.into_iter().find(|p| p.id == id)
        .context("Gemeinsamer Factory-Projektstand fehlt; Veröffentlichung wird erneut versucht")?;
    if let Some(source) = source {
        // Include legacy managed publications whose private repository is no
        // longer the configured source. The journal pins the exact result.
        offer(client, runner, reg, &mut project_spec, "cache".into(), format!("{runner}/cache"),
            source, commit.to_owned()).await?;
    }
    project(client, runner, root, reg, project_spec, journal).await?;
    let confirmed = client.sync_projects(runner, reg).await?.into_iter().find(|p| p.id == id)
        .and_then(|p| p.state.head).context("Factory-main wurde noch nicht bestätigt")?;
    tokio::task::block_in_place(|| {
        git(&repo(root, id), &["merge-base", "--is-ancestor", commit, &confirmed])
            .context("Veröffentlichter Commit fehlt im gemeinsamen Factory-main; Übernahme erneut versuchen")
    })?;
    Ok(())
}


fn legacy(root: &Path, p: &wire::Project, runner: RunnerId, journal: &Path, server: &str) -> Result<Option<PathBuf>> {
    let Some(source) = p.legacy.as_ref() else { return Ok(None); };
    crate::managed::resolve_legacy(journal, server, runner, &WorkspaceSpec {
        project_id: p.id, branch: String::new(), base_branch: p.branch.clone(), checkpoint: None, target_git: None,
        setup: Some(ProjectSetup { runner_id: runner, repository_source: source.clone(), repository_path: String::new(),
            service_registration: String::new(), harness: None }),
    }, root)
}

fn seed(cache: &Path) -> Result<String> {
    init(cache, "")?;
    let tree = git(cache, &["mktree"])?;
    git_env(cache, &["commit-tree", &tree, "-m", "Initialize Factory project"], &[
        ("GIT_AUTHOR_NAME", "YoloForge"), ("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid"),
        ("GIT_COMMITTER_NAME", "YoloForge"), ("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid"),
        ("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z"), ("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z"),
    ])
}

async fn offer(client: &FactoryClient, runner: RunnerId, reg: RegistrationId, p: &mut wire::Project,
    source: String, key: String, path: &Path, oid: String) -> Result<()> {
    if p.state.observed.get(&key) == Some(&oid) { return Ok(()); }
    let bundle = if p.state.head.as_ref() == Some(&oid) || p.state.observed.values().any(|v| *v == oid) { None }
        else { Some(tokio::task::block_in_place(|| bundle(path, &oid, p.state.head.as_deref()))?) };
    p.state = client.sync_offer(runner, p.id, &wire::Input { registration: reg, source, oid, error: None },
        bundle.as_ref().map(|(_, path)| path.as_path())).await?;
    Ok(())
}

fn external(root: &Path, url: &str, reference: &str, previous: Option<&str>) -> Result<Option<(tempfile::TempDir, PathBuf, String)>> {
    let opts = ["-c", "protocol.allow=never", "-c", "protocol.ssh.allow=always", "-c", "protocol.https.allow=always"];
    let remote = git_network(root, &[&opts[..], &["ls-remote", "--refs", "--", url, reference]].concat())?;
    let (oid, actual) = remote.split_once('\t').context("Externer Basisbranch fehlt")?;
    ensure!(valid_git_oid(oid) && actual == reference, "Ungültige externe Git-Referenz");
    if previous == Some(oid) { return Ok(None); }
    let tmp = tempfile::tempdir()?;
    let path = fs::canonicalize(tmp.path())?;
    init(&path, oid)?;
    git_network(&path, &[&opts[..], &["fetch", "--no-tags", "--no-write-fetch-head", "--", url, &format!("{reference}:refs/factory/external")]].concat())?;
    let fetched = tip(&path, "refs/factory/external").context("Externer Commit fehlt")?;
    Ok(Some((tmp, path, fetched)))
}

async fn project_inner(client: &FactoryClient, runner: RunnerId, root: &Path, reg: RegistrationId, mut p: wire::Project, journal: &Path) -> Result<()> {
    if let Some(request) = p.state.repairs.get(&runner.to_string()).copied() {
        let head = p.state.head.clone().context("Factory-Stand für Sync-Reparatur fehlt")?;
        return with_activity(client, runner, reg, p.id, &head,
            repair::apply(client, runner, root, reg, &p, request, &head, journal)).await;
    }
    let cache = repo(root, p.id);
    let reference = format!("refs/heads/{}", p.branch);
    let (current, applied) = tokio::task::block_in_place(|| (tip(&cache, &reference), tip(&cache, APPLIED)));
    if p.authoritative {
        let head = p.state.head.clone().context("Bestätigter Factory-Stand fehlt")?;
        tokio::task::block_in_place(||init(&cache,&head))?;
        let apply = apply_base(client, runner, reg, &p, &cache, &head, current.as_deref(), applied.as_deref());
        let inactive=!tokio::task::block_in_place(||cache_branch_checked_out(&cache,&reference))?;
        if (inactive && current.as_deref() != Some(&head)) || applied.as_deref() != Some(&head) {
            with_activity(client, runner, reg, p.id, &head, apply).await?;
        } else { apply.await?; }
        // Personal checkouts receive a tracking ref only. Never change HEAD,
        // local branches, the index or files, and never block runner readiness.
        for raw in &p.personal {
            let result=tokio::task::block_in_place(||update_personal_tracking(raw,&cache,&p.branch,&head));
            if let Err(error) = result { eprintln!("Persönliche Arbeitskopie {}: {error:#}", p.id); }
        }
        return Ok(());
    }
    if let Some(oid) = current.as_ref().filter(|oid| Some(*oid) != applied.as_ref()) {
        offer(client, runner, reg, &mut p, "cache".into(), format!("{runner}/cache"), &cache, oid.clone()).await?;
    }
    let old = tokio::task::block_in_place(|| legacy(root, &p, runner, journal, client.base_url()))?;
    if let Some(path) = old.as_ref() {
        if let Some(oid) = tokio::task::block_in_place(|| tip(path, &reference)) {
            offer(client, runner, reg, &mut p, "legacy".into(), format!("{runner}/legacy"), path, oid).await?;
        }
    }
    let mut locals = Vec::new();
    for (index, raw) in p.local.clone().iter().enumerate() {
        let key = format!("{runner}/local/{:x}", Sha256::digest(raw.as_bytes()));
        let path = tokio::task::block_in_place(|| local_path(raw))?;
        if let Some(oid) = tokio::task::block_in_place(|| tip(&path, &reference)) {
            offer(client, runner, reg, &mut p, format!("local-{index}"), key.clone(), &path, oid).await?;
        }
        locals.push((key, path));
    }
    if p.initialize && p.state.observed.is_empty() && old.is_none() && locals.is_empty() {
        let oid = tokio::task::block_in_place(|| seed(&cache))?;
        offer(client, runner, reg, &mut p, "cache".into(), format!("{runner}/cache"), &cache, oid).await?;
    }
    // Migration sources are evidence, not destinations. Only a subsequent
    // authoritative pass is allowed to update the runner's private cache.
    Ok(())
}

fn update_personal_tracking(raw: &str, cache: &Path, branch: &str, head: &str) -> Result<()> {
    let path = local_path(raw)?;
    ensure!(git(&path, &["rev-parse", "--is-inside-work-tree"])? == "true", "Pfad ist keine Arbeitskopie");
    // At least one shared ancestor is required before registering a new ref.
    // A branch and its original checkout are never repointed by this fetch.
    let reference = format!("refs/remotes/factory/{branch}");
    if tip(&path, &reference).as_deref() == Some(head) { return Ok(()); }
    let probe = tempfile::tempdir()?;
    let probe_path=fs::canonicalize(probe.path())?;
    init(&probe_path, head)?;
    fetch(&probe_path, &path, "HEAD:refs/factory/personal-probe")?;
    fetch(&probe_path, cache, head)?;
    git(&probe_path, &["merge-base", head, "refs/factory/personal-probe"])
        .context("Arbeitskopie gehört nicht zum bestätigten Factory-Stand")?;
    fetch(&path, cache, &format!("+{head}:{reference}"))
}

async fn with_activity(client: &FactoryClient, runner: RunnerId, reg: RegistrationId, id: ProjectId, head: &str,
    work: impl std::future::Future<Output = Result<()>>,
) -> Result<()> {
    let attempt = RequestId::new();
    let active = wire::Activity { attempt, oid: head.into(), active: true };
    // Telemetry is optional, including during rolling upgrades. Never fail a sync over it.
    if client.sync_activity(runner, reg, id, &active).await.is_err() {
        return work.await;
    }
    let result = tokio::select! {
        result = work => result,
        () = async {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                let _ = client.sync_activity(runner, reg, id, &active).await;
            }
        } => unreachable!(),
    };
    let _ = client.sync_activity(runner, reg, id, &wire::Activity { active: false, ..active }).await;
    result
}

async fn apply_base(client: &FactoryClient, runner: RunnerId, reg: RegistrationId, p: &wire::Project,
    cache: &Path, head: &str, current: Option<&str>, applied: Option<&str>,
) -> Result<()> {
    let input = wire::Input { registration: reg, source: String::new(), oid: head.into(), error: None };
    let missing = tokio::task::block_in_place(|| -> Result<bool> {
        init(cache, head)?;
        Ok(tip(cache, head).is_none())
    })?;
    let bundle = if missing {
        let request = wire::Download { oid: head.into(), from: applied.map(str::to_owned) };
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("base.bundle");
        client.sync_bundle(runner, reg, p.id, &request, &path).await?;
        Some((dir, path))
    } else { None };
    tokio::task::block_in_place(|| -> Result<()> {
        if let Some((_, path)) = &bundle { import(cache, head, path)?; }
        pin_sync_commit(cache, head)?;
        align_cache(cache, &p.branch, head, current, applied, current)?;
        Ok(())
    })?;
    // A ready cache is not proof that the user's main was updated.
    client.sync_ack(runner, p.id, &input).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_bundle_excludes_shared_history_when_factory_head_diverged() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        let base = checkout(&source);
        let receiver = tmp.path().join("receiver");
        init(&receiver, &base).unwrap();
        fetch(&receiver, &source, &format!("{base}:refs/heads/main")).unwrap();
        let reviewed = commit_file(&source, "reviewed", "approved change\n");
        git(&source, &["checkout", "-b", "factory-main", &base]).unwrap();
        let factory_head = commit_file(&source, "other", "concurrent change\n");
        assert_eq!(integration_bundle_base(&receiver, Some(&factory_head), &base), base);
        assert_eq!(integration_bundle_base(&source, Some(&factory_head), &base), factory_head);
        for shared in [&factory_head, &base] {
            let (_dir, pack) = bundle(&source, &reviewed, Some(shared)).unwrap();
            let bytes = fs::read(&pack).unwrap();
            let header = String::from_utf8_lossy(&bytes[..bytes.iter()
                .position(|byte| *byte == 0).unwrap_or(bytes.len())]);
            assert!(header.lines().any(|line| line.starts_with(&format!("-{base} "))),
                "Reviewed exports must exclude history already shared with the Factory");
            git_bulk(&receiver, &["bundle", "unbundle", &git_path(&pack).unwrap()]).unwrap();
            assert_eq!(tip(&receiver, &reviewed), Some(reviewed.clone()));
        }
        assert_eq!(tip(&source, "HEAD"), Some(factory_head));
        assert_eq!(tip(&receiver, "refs/heads/main"), Some(base));
    }

    #[tokio::test(flavor="multi_thread")]
    async fn legacy_factory_main_sync_needs_no_new_tag_or_release_endpoint() {
        use axum::{routing::post,Json,Router};
        use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
        let directory=tempfile::tempdir().unwrap();
        let root=directory.path().canonicalize().unwrap();
        let source=root.join("source");
        let head=checkout(&source);
        let project=ProjectId::new();let runner=RunnerId::new();let registration=RegistrationId::new();
        let cache=repo(&root,project);
        init(&cache,&head).unwrap();
        fetch(&cache,&source,&format!("{head}:refs/heads/main")).unwrap();
        git(&cache,&["update-ref",APPLIED,&head]).unwrap();
        let acknowledgements=Arc::new(AtomicUsize::new(0));
        let unexpected=Arc::new(AtomicUsize::new(0));
        let app=Router::new().route(&format!("/v1/runners/{runner}/project-sync/{project}"),post({
            let acknowledgements=acknowledgements.clone();
            move |headers:axum::http::HeaderMap| {
                assert_eq!(headers[factory_protocol::RUNNER_HEADER],registration.to_string());
                acknowledgements.fetch_add(1,Ordering::SeqCst);
                async {Json(())}
            }
        })).fallback({
            let unexpected=unexpected.clone();
            move || {
                unexpected.fetch_add(1,Ordering::SeqCst);
                async {axum::http::StatusCode::NOT_FOUND}
            }
        });
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=FactoryClient::new(&format!("http://{}",listener.local_addr().unwrap()),
            "legacy-main-test-token-at-least-32-bytes").unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let spec=wire::Project {id:project,branch:"main".into(),local:vec![],legacy:None,external:None,
            initialize:false,authoritative:true,personal:vec![],
            state:wire::State {head:Some(head.clone()),..Default::default()}};
        project_inner(&client,runner,&root,registration,spec,&root.join("journal")).await.unwrap();
        assert_eq!(acknowledgements.load(Ordering::SeqCst),1);
        assert_eq!(unexpected.load(Ordering::SeqCst),0,"Installing the Factory must not require its new endpoints");
        assert_eq!(tip(&cache, "refs/heads/main").as_ref(), Some(&head));
        assert!(!root.join(".project-main").exists(), "Sync must not create additional Chat copies");
        server.abort();
    }

    #[tokio::test(flavor="multi_thread")]
    async fn tag_only_changes_roundtrip_through_factory_without_an_external_remote() {
        use axum::{body::Bytes, routing::get, Json, Router};
        use factory_platform::git_tags as tags;
        use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
        let directory=tempfile::tempdir().unwrap();
        let factory=directory.path().join("factory");
        let laptop=directory.path().join("laptop");
        let other=directory.path().join("other");
        std::fs::create_dir(&factory).unwrap();
        git(&factory,&["init","-b","main"]).unwrap();
        git(&factory,&["-c","user.name=Test","-c","user.email=test@example.invalid",
            "-c","commit.gpgsign=false","commit","--allow-empty","-m","main"]).unwrap();
        let head=tip(&factory,"HEAD").unwrap();
        for target in [&laptop,&other] {
            git_bulk(directory.path(),&["clone","--no-tags","--",
                factory.to_str().unwrap(),target.to_str().unwrap()]).unwrap();
            git(target,&["remote","remove","origin"]).unwrap();
        }
        let runner=RunnerId::new();let registration=RegistrationId::new();let project=ProjectId::new();
        let endpoint=format!("/v1/runners/{runner}/sync/{project}/git-tags");
        let packs=Arc::new(AtomicUsize::new(0));
        let app=Router::new().route(&endpoint,get({
            let factory=factory.clone();let head=head.clone();
            move |headers:axum::http::HeaderMap| {
                assert_eq!(headers[factory_protocol::RUNNER_HEADER],registration.to_string());
                let state=wire::TagState {head:head.clone(),tags:tags::list(&factory,git_bulk).unwrap()};
                async move {Json(state)}
            }
        }).patch({
            let factory=factory.clone();
            move |Json(wanted):Json<tags::Tags>| {
                let present=tags::available(&factory,&wanted,git_bulk);
                tags::publish(&factory,&present,git_bulk).unwrap();
                let missing=tags::additions(&wanted,&present).unwrap();
                async move {Json(missing)}
            }
        }).put({
            let factory=factory.clone();let head=head.clone();let packs=packs.clone();
            move |body:Bytes| {
                packs.fetch_add(1,Ordering::SeqCst);
                let bundle=tempfile::NamedTempFile::new().unwrap();
                std::fs::write(bundle.path(),body).unwrap();
                let incoming=tags::ingest(&factory,bundle.path(),None,git_bulk).unwrap();
                tags::publish(&factory,&incoming,git_bulk).unwrap();
                let state=wire::TagState {head:head.clone(),tags:tags::list(&factory,git_bulk).unwrap()};
                async move {Json(state)}
            }
        }).post({
            let factory=factory.clone();let packs=packs.clone();
            move |Json(selected):Json<wire::TagDownload>| {
                packs.fetch_add(1,Ordering::SeqCst);
                let (_dir,bundle)=tags::bundle(&factory,&selected.tags,selected.from.as_deref(),git_bulk).unwrap();
                let body=std::fs::read(bundle).unwrap();
                async move {body}
            }
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let client=FactoryClient::new(&url,"tag-sync-test-token-at-least-32-bytes").unwrap();
        git(&laptop,&["tag","light"]).unwrap();
        client.sync_git_tags(project,Some((runner,registration)),&laptop,git_bulk).await.unwrap();
        client.sync_git_tags(project,Some((runner,registration)),&other,git_bulk).await.unwrap();
        assert_eq!(packs.load(Ordering::SeqCst),0,"Tags whose commit is present need no history transfer");
        git(&laptop,&["-c","user.name=Test","-c","user.email=test@example.invalid",
            "-c","tag.gpgsign=false","tag","-a","annotated","-m","unchanged original tag"]).unwrap();
        client.sync_git_tags(project,Some((runner,registration)),&laptop,git_bulk).await.unwrap();
        client.sync_git_tags(project,Some((runner,registration)),&other,git_bulk).await.unwrap();
        assert_eq!(tags::list(&factory,git_bulk).unwrap(),tags::list(&laptop,git_bulk).unwrap());
        assert_eq!(tags::list(&factory,git_bulk).unwrap(),tags::list(&other,git_bulk).unwrap());
        let transferred=packs.load(Ordering::SeqCst);
        assert_eq!(transferred,2,"Only the new annotated object travels in each direction");
        client.sync_git_tags(project,Some((runner,registration)),&other,git_bulk).await.unwrap();
        assert_eq!(packs.load(Ordering::SeqCst),transferred,"An unchanged tag set transfers no bundles");
        for repo in [&factory,&laptop,&other] {assert_eq!(tip(repo,"HEAD").as_ref(),Some(&head));}
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sync_recovers_after_factory_endpoint_upgrade_without_a_new_heartbeat_lease() {
        use axum::{routing::get, Json, Router, response::IntoResponse};
        use clap::Parser;
        use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
        let events = Arc::new(AtomicUsize::new(0));
        let reads = Arc::new(AtomicUsize::new(0));
        let (ready, mut resumed) = tokio::sync::mpsc::unbounded_channel();
        let runner = RunnerId::new();
        let registration = RegistrationId::new();
        let cursor = RequestId::new();
        let app = Router::new()
            .route(&format!("/v1/runners/{runner}/sync-events"), get({
                let events = events.clone();
                move || {
                    let attempt = events.fetch_add(1, Ordering::SeqCst);
                    async move {
                        if attempt == 0 {
                            return (reqwest::StatusCode::NOT_FOUND, Json(factory_protocol::ApiError {
                                code: factory_protocol::ErrorCode::NotFound, message: "Route not found".into(),
                                request_id: RequestId::new(), current_revision: None,
                            })).into_response();
                        }
                        if attempt > 1 { return std::future::pending().await; }
                        Json(cursor).into_response()
                    }
                }
            }))
            .route(&format!("/v1/runners/{runner}/project-sync"), get({
                let reads = reads.clone();
                move |headers: axum::http::HeaderMap| {
                    assert_eq!(headers[factory_protocol::RUNNER_HEADER], registration.to_string());
                    if reads.fetch_add(1, Ordering::SeqCst) >= 2 { let _ = ready.send(()); }
                    async { Json(Vec::<wire::Project>::new()) }
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), &"t".repeat(32)).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
        let root = tempfile::tempdir().unwrap();
        let mut args = Args::parse_from(["factory-runner", "--id", &runner.to_string(), "--name", "test"]);
        args.workspace_root = Some(root.path().to_owned());
        let journal = root.path().join("unused.sqlite3");
        let worker = tokio::spawn(async move { maintain(&client, &args, registration, &journal).await; });
        tokio::time::timeout(std::time::Duration::from_secs(8), resumed.recv()).await.unwrap().unwrap();
        assert!(events.load(Ordering::SeqCst) >= 2);
        assert!(!root.path().join("unused.sqlite3").exists(), "Sync recovery needs no command journal or database");
        worker.abort();
        let _ = worker.await;
        server.abort();
    }

    fn workspace_command(project: ProjectId, oid: &str) -> RunnerCommand {
        let runner = RunnerId::new();
        let stream = StreamId::new();
        serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":stream,"runner_id":runner,
            "ownership_epoch":1,"kind":"prepare_workspace","state":"accepted","created_unix_ms":1,
            "workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),"base_branch":"main",
                "setup":{"runner_id":runner,"repository_source":format!("{SYNC_REPOSITORY_PREFIX}{oid}"),
                    "repository_path":"","service_registration":""}}
        })).unwrap()
    }

    #[test]
    fn workspace_base_is_pinned_and_never_relocates_an_existing_session_or_engineer() {
        let project = ProjectId::new();
        let oid = "a".repeat(40);
        let mut command = workspace_command(project, &oid);
        assert_eq!(workspace_base(&command), Some((project, oid.as_str())));
        command.kind = CommandKind::RunAgent;
        assert_eq!(workspace_base(&command), None);
        command.kind = CommandKind::PrepareWorkspace;
        command.workspace_spec.as_mut().unwrap().branch = factory_protocol::releases::AGENT_WORKSPACE.into();
        assert_eq!(workspace_base(&command), None);
        command.workspace_spec.as_mut().unwrap().branch = "chat".into();
        command.workspace_spec.as_mut().unwrap().setup.as_mut().unwrap().repository_source = "factory:sync:invalid".into();
        assert_eq!(workspace_base(&command), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn manual_and_chat_workspaces_download_missing_base_without_background_sync() {
        use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
        use axum::{routing::get, Router, response::IntoResponse};
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let source = root.join("source");
        let oid = checkout(&source);
        git(&source, &["update-ref", &format!("refs/factory/commits/{oid}"), &oid]).unwrap();
        let bundle_path = root.join("base.bundle");
        git(&source, &["bundle", "create", git_path(&bundle_path).unwrap().as_ref(),
            &format!("refs/factory/commits/{oid}")]).unwrap();
        let bytes = fs::read(&bundle_path).unwrap();
        git(&source, &["commit", "--allow-empty", "-m", "newer personal head"]).unwrap();
        let personal_head = tip(&source, "HEAD");
        fs::write(source.join("base"), "personal changes\n").unwrap();
        fs::write(source.join("untracked"), "keep me\n").unwrap();
        let project = ProjectId::new();
        let command = workspace_command(project, &oid);
        let requests = Arc::new(AtomicUsize::new(0));
        let count = requests.clone();
        let requested_oid = oid.clone();
        let project_spec = wire::Project {
            id: project, branch: "main".into(), local: vec![], legacy: None, external: None,
            initialize: false, authoritative: true,
            personal: vec!["C:/nonexistent/personal".into(), "/nonexistent/personal".into()],
            state: wire::State { head: Some(oid.clone()), ..Default::default() },
        };
        let app = Router::new().route(
            &format!("/v1/runners/{}/project-sync", command.runner_id),
            get(move || { let spec = project_spec.clone(); async move { axum::Json(vec![spec]) } }),
        ).route(
            &format!("/v1/runners/{}/project-sync/{project}", command.runner_id),
            get(move |axum::extract::Query(query): axum::extract::Query<wire::Download>| {
                let count = count.clone();
                let bytes = bytes.clone();
                let expected = requested_oid.clone();
                async move {
                    assert_eq!(query.oid, expected);
                    assert!(query.from.is_none(), "A cold cache needs a self-contained bundle");
                    if count.fetch_add(1, Ordering::SeqCst) == 0 {
                        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                    bytes.into_response()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), &"t".repeat(32)).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
        let registration = RegistrationId::new();
        assert!(fetch_workspace_base(&client, command.runner_id, registration, &command, &root).await.is_err());
        assert!(tip(&repo(&root, project), &oid).is_none());
        fetch_workspace_base(&client, command.runner_id, registration, &command, &root).await.unwrap();
        // The base can be used without syncing a main branch or publishing a
        // readiness receipt. Repeating preparation does not download it again.
        fetch_workspace_base(&client, command.runner_id, registration, &command, &root).await.unwrap();
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        let cache = repo(&root, project);
        assert_eq!(tip(&cache, &format!("refs/factory/commits/{oid}")), Some(oid.clone()));
        assert!(tip(&cache, APPLIED).is_none());
        assert!(tip(&cache, "refs/heads/main").is_none());
        let journal = crate::journal::Journal::open(&root.join("runner.db"), "http://test", command.runner_id).unwrap();
        let output = crate::workspace::prepare(&journal, &command, None, &root);
        let CommandOutput::Workspace { workspace } = output else {panic!("Preparation failed: {output:?}")};
        assert_eq!(workspace.base_commit, oid);
        assert_eq!(tip(Path::new(&workspace.path), "HEAD"), Some(oid.clone()));
        assert_eq!(tip(&source, "HEAD"), personal_head);
        assert_eq!(fs::read(source.join("base")).unwrap(), b"personal changes\n");
        assert_eq!(fs::read(source.join("untracked")).unwrap(), b"keep me\n");
        let chat_root = root.join("chat runner root");
        let mut chat = command.clone();
        chat.id = CommandId::new();
        chat.kind = CommandKind::RunAgent;
        chat.workspace_spec.as_mut().unwrap().branch = factory_protocol::directs::CHECKOUT_WORKSPACE.into();
        chat.workspace_spec.as_mut().unwrap().setup = None;
        ensure_chat_repository(&client, registration, &journal, &chat, &chat_root).await.unwrap();
        let chat_workspace = crate::workspace::chat_workspace(&journal, &chat, &chat_root).unwrap();
        assert!(Path::new(&chat_workspace.path).canonicalize().unwrap().starts_with(&chat_root));
        assert_eq!(tip(Path::new(&chat_workspace.path), "HEAD"), Some(oid));
        assert_eq!(requests.load(Ordering::SeqCst), 3);
        server.abort();
        // An existing Runner main needs no server, personal paths or readiness receipt.
        fs::write(Path::new(&chat_workspace.path).join("untracked"), "chat changes").unwrap();
        git(&repo(&chat_root, project), &["update-ref", "-d", "refs/heads/main"]).unwrap();
        ensure_chat_repository(&client, registration, &journal, &chat, &chat_root).await.unwrap();
        assert_eq!(crate::workspace::chat_workspace(&journal, &chat, &chat_root).unwrap(), chat_workspace);
        assert_eq!(fs::read(Path::new(&chat_workspace.path).join("untracked")).unwrap(), b"chat changes");
    }

    fn checkout(path: &Path) -> String {
        fs::create_dir(path).unwrap();
        git(path, &["init", "-b", "main"]).unwrap();
        git(path, &["config", "user.name", "Test"]).unwrap();
        git(path, &["config", "user.email", "test@example.com"]).unwrap();
        fs::write(path.join("base"), "base\n").unwrap();
        git(path, &["add", "base"]).unwrap();
        git(path, &["commit", "-m", "base"]).unwrap();
        tip(path, "HEAD").unwrap()
    }

    fn commit_file(path: &Path, name: &str, content: &str) -> String {
        fs::write(path.join(name), content).unwrap();
        git(path, &["add", "--", name]).unwrap();
        git(path, &["commit", "-m", name]).unwrap();
        tip(path, "HEAD").unwrap()
    }

    #[test]
    fn path_verification_accepts_a_moved_dirty_checkout_without_writing_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let old = root.join("old");
        let moved = root.join("moved");
        let managed = root.join("runner");
        fs::create_dir(&managed).unwrap();
        let base = checkout(&old);
        fs::write(old.join("base"), "not committed\n").unwrap();
        fs::rename(&old, &moved).unwrap();

        verify_personal_path(moved.to_str().unwrap(), &base, &managed).unwrap();
        assert!(verify_personal_path(old.to_str().unwrap(), &base, &managed).is_err());
        assert!(verify_personal_path(moved.to_str().unwrap(), &base, &root).is_err());
        assert!(verify_personal_path(moved.to_str().unwrap(), &"f".repeat(40), &managed).is_err());
        assert_eq!(tip(&moved, "refs/heads/main").as_deref(), Some(base.as_str()));
        assert_eq!(git(&moved, &["show", ":base"]).unwrap(), "base");
        assert_eq!(fs::read(moved.join("base")).unwrap(), b"not committed\n");
        assert!(tip(&moved, "refs/remotes/factory/main").is_none());
    }

    #[test]
    fn personal_tracking_updates_only_the_factory_ref_and_rejects_an_unrelated_checkout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let personal = root.join("personal");
        let base = checkout(&personal);
        let upstream = root.join("upstream");
        git_bulk(&root, &["clone", "--", &git_path(&personal).unwrap(), &git_path(&upstream).unwrap()]).unwrap();
        git(&upstream, &["config", "user.name", "Test"]).unwrap();
        git(&upstream, &["config", "user.email", "test@example.com"]).unwrap();
        let confirmed = commit_file(&upstream, "confirmed", "factory\n");
        let local = commit_file(&personal, "local", "private\n");
        fs::write(personal.join("base"), "staged\n").unwrap();
        git(&personal, &["add", "base"]).unwrap();
        fs::write(personal.join("base"), "draft\n").unwrap();
        update_personal_tracking(personal.to_str().unwrap(), &upstream, "main", &confirmed).unwrap();
        assert_eq!(tip(&personal, "refs/remotes/factory/main"), Some(confirmed.clone()));
        assert_eq!(tip(&personal, "HEAD"), Some(local));
        assert_eq!(git(&personal, &["show", ":base"]).unwrap(), "staged");
        assert_eq!(fs::read(personal.join("base")).unwrap(), b"draft\n");
        let other = root.join("other");
        checkout(&other);
        git(&other, &["checkout", "--orphan", "unrelated"]).unwrap();
        git(&other, &["commit", "-m", "different root"]).unwrap();
        assert_ne!(tip(&other, "HEAD"), Some(base));
        assert!(update_personal_tracking(other.to_str().unwrap(), &upstream, "main", &confirmed).is_err());
        assert!(tip(&other, "refs/remotes/factory/main").is_none());
    }

    #[test]
    fn sync_project_folder_diagnostics_distinguish_missing_plain_and_nested_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Projekt mit Leerzeichen");
        let raw = path.to_str().unwrap();
        assert!(format!("{:#}", local_path(raw).unwrap_err()).contains("Ordner fehlt auf dem Runner"));
        fs::create_dir(&path).unwrap();
        assert!(format!("{:#}", local_path(raw).unwrap_err()).contains("Git erkennt keinen Checkout"));
        fs::remove_dir(&path).unwrap();
        checkout(&path);
        assert_eq!(local_path(raw).unwrap(), path.canonicalize().unwrap());
        let nested = path.join("unterordner");
        fs::create_dir(&nested).unwrap();
        assert!(format!("{:#}", local_path(nested.to_str().unwrap()).unwrap_err()).contains("Checkout-Hauptordner"));
    }

    #[test]
    fn sync_updates_checked_out_main_but_preserves_feature_branches_and_dirty_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let local = root.join("local");
        let base = checkout(&local);
        let upstream = root.join("upstream");
        git_bulk(&root, &["clone", "--", &git_path(&local).unwrap(), &git_path(&upstream).unwrap()]).unwrap();
        git(&upstream, &["config", "user.name", "Test"]).unwrap();
        git(&upstream, &["config", "user.email", "test@example.com"]).unwrap();
        let head = commit_file(&upstream, "reviewer", "formatted\n");
        fs::write(local.join("base"), "uncommitted\n").unwrap();
        assert!(align(&local, &upstream, "main", &head, None).is_err());
        assert_eq!(tip(&local, "HEAD").unwrap(), base);
        assert_eq!(fs::read_to_string(local.join("base")).unwrap(), "uncommitted\n");
        fs::write(local.join("base"), "base\n").unwrap();
        align(&local, &upstream, "main", &head, None).unwrap();
        assert_eq!(tip(&local, "HEAD").unwrap(), head);
        assert_eq!(fs::read_to_string(local.join("reviewer")).unwrap(), "formatted\n");
        fs::write(local.join("notes.txt"), "untracked draft\n").unwrap();
        align(&local, &upstream, "main", &head, None).unwrap();
        assert_eq!(fs::read_to_string(local.join("notes.txt")).unwrap(), "untracked draft\n");
        fs::write(local.join("reviewer"), "old or locally edited representation\n").unwrap();
        assert!(align(&local, &upstream, "main", &head, None).is_err(),
            "Matching refs alone do not prove that the local checkout reflects main");
        fs::write(local.join("reviewer"), "formatted\n").unwrap();
        git(&local, &["checkout", "-b", "feature"]).unwrap();
        fs::write(local.join("base"), "feature draft\n").unwrap();
        let next = commit_file(&upstream, "next", "next\n");
        align(&local, &upstream, "main", &next, None).unwrap();
        assert_eq!(tip(&local, "refs/heads/main").unwrap(), next);
        assert_eq!(tip(&local, "HEAD").unwrap(), head);
        assert_eq!(git(&local, &["symbolic-ref", "--short", "HEAD"]).unwrap(), "feature");
        assert_eq!(fs::read_to_string(local.join("base")).unwrap(), "feature draft\n");
        assert!(!local.join("next").exists());
        let legacy = root.join("legacy.git");
        git_bulk(&root, &["clone", "--bare", "--", &git_path(&local).unwrap(), &git_path(&legacy).unwrap()]).unwrap();
        let linked = root.join("linked-main");
        git_bulk(&legacy, &["worktree", "add", &git_path(&linked).unwrap(), "main"]).unwrap();
        let latest = commit_file(&upstream, "latest", "latest\n");
        align(&legacy, &upstream, "main", &latest, None).unwrap();
        assert_eq!(tip(&legacy, "refs/heads/main").unwrap(), latest);
        assert_eq!(tip(&linked, "HEAD").unwrap(), latest);
        assert_eq!(fs::read_to_string(linked.join("latest")).unwrap(), "latest\n");
        assert!(git(&linked, &["status", "--porcelain"]).unwrap().is_empty(),
            "Updating a bare legacy ref must not leave a checked-out main with a stale index");
        // Even ignored incoming paths must never be overwritten.
        fs::write(legacy.join("info/exclude"), "incoming\n").unwrap();
        fs::write(linked.join("incoming"), "ignored local data\n").unwrap();
        let obstructed = commit_file(&upstream, "incoming", "remote data\n");
        assert!(align(&legacy, &upstream, "main", &obstructed, None).is_err());
        assert_eq!(tip(&linked, "HEAD").unwrap(), latest);
        assert_eq!(fs::read_to_string(linked.join("incoming")).unwrap(), "ignored local data\n");
    }

    #[test]
    fn sync_cache_retains_displaced_commits_without_duplicate_backup_writes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let local = root.join("local");
        let base = checkout(&local);
        let head = commit_file(&local, "next", "new shared main\n");
        for already_pinned in [false, true] {
            let cache = root.join(format!("cache-{already_pinned}"));
            #[cfg(windows)]
            let cache = {
                let mut path = cache;
                while path.as_os_str().len() < 210 {
                    path.push("runner-private-project-cache");
                }
                path
            };
            init(&cache, &head).unwrap();
            fetch(&cache, &local, &format!("{head}:refs/heads/main")).unwrap();
            git(&cache, &["update-ref", "refs/heads/main", &base]).unwrap();
            git(&cache, &["update-ref", APPLIED, &base]).unwrap();
            pin_sync_commit(&cache, &head).unwrap();
            let pin = format!("refs/factory/commits/{base}");
            let pin_lock = cache.join(format!("{pin}.lock"));
            if already_pinned {
                pin_sync_commit(&cache, &base).unwrap();
                fs::write(&pin_lock, format!("{base}\n")).unwrap();
            }
            // Reproduce the interrupted old backup write. Neither stale nor
            // active locks on that obsolete duplicate may gate canonical sync.
            let backup = cache.join(format!("refs/yoloforge/sync-backups/{base}"));
            let backup_lock = backup.with_extension("lock");
            fs::create_dir_all(backup_lock.parent().unwrap()).unwrap();
            fs::write(&backup_lock, format!("{base}\n")).unwrap();
            let mut options = fs::OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(0);
            }
            let active_lock = options.open(&backup_lock).unwrap();
            align_cache(&cache, "main", &head, Some(&base), Some(&base), None).unwrap();
            align_cache(&cache, "main", &head, Some(&head), Some(&head), None).unwrap();
            assert_eq!(tip(&cache, "refs/heads/main").as_ref(), Some(&head));
            assert_eq!(tip(&cache, APPLIED).as_ref(), Some(&head));
            assert_eq!(tip(&cache, &pin).as_ref(), Some(&base), "Displaced commits remain retained");
            drop(active_lock);
            assert_eq!(fs::read_to_string(&backup_lock).unwrap(), format!("{base}\n"));
            assert!(!backup.exists(), "No redundant backup reference is created");
            if already_pinned {
                assert_eq!(fs::read_to_string(&pin_lock).unwrap(), format!("{base}\n"),
                    "An existing immutable pin is never rewritten or its lock deleted");
            }
        }
    }

    #[test]
    fn sync_cache_never_silently_rewinds_an_unmerged_or_concurrently_published_main() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let local = root.join("local");
        let base = checkout(&local);
        let head = commit_file(&local, "published", "keep me\n");
        let cache = root.join("cache");
        init(&cache, &head).unwrap();
        fetch(&cache, &local, &format!("{head}:refs/heads/main")).unwrap();
        git(&cache, &["update-ref", APPLIED, &base]).unwrap();
        assert!(align_cache(&cache, "main", &base, Some(&head), Some(&base), None).is_err());
        assert_eq!(tip(&cache, "refs/heads/main").unwrap(), head);
        assert!(align_cache(&cache, "main", &head, Some(&base), Some(&base), None).is_err(),
            "CAS must reject a publication that raced the sync pass");
        assert_eq!(tip(&cache, "refs/heads/main").unwrap(), head);
        assert_eq!(tip(&cache, APPLIED).unwrap(), base);
        align_cache(&cache, "main", &head, Some(&head), Some(&base), None).unwrap();
        assert_eq!(tip(&cache, APPLIED).unwrap(), head);
    }

    #[cfg(windows)]
    #[test]
    fn reviewed_bundle_reads_parent_objects_from_long_windows_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let mut source = fs::canonicalize(tmp.path()).unwrap();
        while source.as_os_str().len() < 210 {
            source.push("runner-project-sync-cache");
        }
        fs::create_dir_all(&source).unwrap();
        let source = fs::canonicalize(source).unwrap();
        let base = seed(&source).unwrap();
        let tree = git(&source, &["rev-parse", &format!("{base}^{{tree}}")]).unwrap();
        let head = git_env(&source, &["commit-tree", &tree, "-p", &base, "-m", "Reviewed snapshot"], &[
            ("GIT_AUTHOR_NAME", "Test"), ("GIT_AUTHOR_EMAIL", "test@example.com"),
            ("GIT_COMMITTER_NAME", "Test"), ("GIT_COMMITTER_EMAIL", "test@example.com"),
        ]).unwrap();
        git(&source, &["update-ref", "refs/heads/main", &head]).unwrap();
        let (_bundle_dir, pack) = bundle(&source, &head, None).unwrap();
        let destination = fs::canonicalize(tmp.path()).unwrap().join("received");
        init(&destination, &head).unwrap();
        git_bulk(&destination, &["bundle", "unbundle", &git_path(&pack).unwrap()]).unwrap();
        assert_eq!(git(&destination, &["rev-parse", &format!("{head}^")]).unwrap(), base);
        git(&destination, &["cat-file", "-e", &format!("{base}^{{commit}}")]).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn two_runners_converge_on_confirmed_cache_without_mutating_local_checkouts() {
        use factory_protocol::*;
        use std::time::Duration;
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let a_path = root.join("a");
        let base = checkout(&a_path);
        let b_path = root.join("b");
        git_bulk(&root, &["clone", "--", &git_path(&a_path).unwrap(), &git_path(&b_path).unwrap()]).unwrap();
        git(&b_path, &["config", "user.name", "Test"]).unwrap();
        git(&b_path, &["config", "user.email", "test@example.com"]).unwrap();
        let store = factoryd::store::Store::open_test(&root.join("server.db")).unwrap();
        let mut p = store.create_project(CreateProject {
            request_id: RequestId::new(), name: "All runner mains".into(), key: None, logo: None,
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
        }).unwrap();
        let token = "test-runner-main-sync-token-at-least-32-characters";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), token).unwrap();
        let app = factoryd::router(token, store.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap();
        });
        let registration = |name: &str| RegisterRunner {
            id: RunnerId::new(), instance_id: InstanceId::new(), name: name.into(),
            location: RunnerLocation::Local, version: env!("CARGO_PKG_VERSION").into(),
            capabilities: crate::registration_capabilities(false).into_iter()
                .chain([factory_protocol::project_checks::CAPABILITY.into()]).collect(),
            opencode: OpenCodeStatus::Ready { version: "test".into() },
        };
        let a = registration("Runner A");
        let b = registration("Runner B");
        let a_reg = client.register(&a).await.unwrap().registration_id;
        let b_reg = client.register(&b).await.unwrap().registration_id;
        // Model real online runners even when fixture Git/pack I/O is slow.
        let heartbeats = {
            let client = client.clone();
            let registrations = [(a.id, a_reg), (b.id, b_reg)];
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(10));
                loop {
                    interval.tick().await;
                    for (id, registration_id) in registrations {
                        let _ = client.heartbeat(id, &Heartbeat {
                             issues: None,
                             claude_catalog: None,
                             claude_usage: None,
                            resources: None,
                            registration_id, opencode: OpenCodeStatus::Ready { version: "test".into() },
                        }).await;
                    }
                }
            })
        };
        for (runner_id, path) in [(a.id, &a_path), (b.id, &b_path)] {
            p = store.set_project_mirror(p.id, SetProjectMirror {
                request_id: RequestId::new(), expected_revision: p.revision, runner_id,
                path: git_path(path).unwrap().into_owned(),
            }).unwrap();
        }
        let a_root = root.join("a-workspaces");
        let b_root = root.join("b-workspaces");
        fs::create_dir(&a_root).unwrap();
        fs::create_dir(&b_root).unwrap();
        for (runner, workspace) in [(a.id, &a_root), (b.id, &b_root)] {
            crate::journal::Journal::open(&workspace.join("runner.db"), client.base_url(), runner).unwrap();
        }
        let spec = client.sync_projects(a.id, a_reg).await.unwrap().remove(0);
        project(&client, a.id, &a_root, a_reg, spec, &a_root.join("runner.db")).await.unwrap();
        let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
        project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
        tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                match client.sync_projects(a.id, a_reg).await {
                    Ok(projects) if projects[0].state.head.is_some() => break,
                    Ok(_) | Err(factory_protocol::client::ClientError::Transport) => {}
                    Err(error) => panic!("Bootstrap sync failed: {error}"),
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }).await.unwrap();
        for (runner, reg, workspace) in [(a.id, a_reg, &a_root), (b.id, b_reg, &b_root)] {
            let spec = client.sync_projects(runner, reg).await.unwrap().remove(0);
            project(&client, runner, workspace, reg, spec, &workspace.join("runner.db")).await.unwrap();
        }
        let status = async |id| {
            client.desktop_presence().await.unwrap().runners.into_iter().find(|r| r.id == id)
                .unwrap().project_sync.unwrap()
        };
        let current = wire::RunnerStatus { projects: 1, behind: 0, blocked: 0, syncing: false };
        assert_eq!(status(a.id).await, current);
        assert_eq!(status(b.id).await, current);
        let presence = client.desktop_presence().await.unwrap();
        let evidence = &presence.runners.iter().find(|r| r.id == b.id).unwrap().project_sync_status[&p.id];
        assert!(evidence.confirmed && !evidence.repair_pending);
        assert_eq!(evidence.applied.as_deref(), Some(base.as_str()));
        let published = commit_file(&a_path, "reviewer", "approved in green\n");
        assert!(confirm_commit(&client,a.id,&a_root,a_reg,p.id,&published,Some(&a_path),
            &a_root.join("runner.db")).await.is_err(),
            "Cache offers cannot bypass explicit project integration after bootstrap");
        let (_bundle_dir,bundle_path)=bundle(&a_path,&published,Some(&base)).unwrap();
        client.submit_integration(&format!("/v1/projects/{}/integrations",p.id),None,
            &wire::PersonalSubmission {oid:published.clone(),runner:Some(a.id),desktop:None},
            &bundle_path).await.unwrap();
        store.integration_tick().unwrap();
        let validation=client.next_project_check(a.id,a_reg).await.unwrap().expect("integration validation job");
        assert!(client.update_project_check(a.id,a_reg,validation.id,
            &factory_protocol::project_checks::Update {exit_code:Some(0),..Default::default()}).await.unwrap());
        store.integration_tick().unwrap();
        confirm_commit(&client,a.id,&a_root,a_reg,p.id,&published,None,&a_root.join("runner.db")).await.unwrap();
        let behind = wire::RunnerStatus { behind: 1, ..current };
        assert_eq!(status(a.id).await, current);
        assert_eq!(status(b.id).await, behind);
        let activity = wire::Activity { attempt: RequestId::new(), oid: published.clone(), active: true };
        assert!(client.sync_activity(b.id, a_reg, p.id, &activity).await.is_err(), "Stale registration must not report activity");
        client.sync_activity(b.id, b_reg, p.id, &activity).await.unwrap();
        assert_eq!(status(b.id).await, wire::RunnerStatus { syncing: true, ..behind });
        client.sync_activity(b.id, b_reg, p.id, &wire::Activity { active: false, ..activity }).await.unwrap();
        assert_eq!(status(b.id).await, behind);
        assert!(confirm_commit(&client, a.id, &a_root, a_reg, p.id, &"f".repeat(40), None, &a_root.join("runner.db")).await.is_err(),
            "A private or absent commit cannot be called published just because the cache is ready");
        fs::write(b_path.join("base"), "draft\n").unwrap();
        let notes = b_path.join("notes.txt");
        fs::write(&notes, "untracked draft\n").unwrap();
        let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
        project(&client,b.id,&b_root,b_reg,spec,&b_root.join("runner.db")).await.unwrap();
        assert_eq!(status(b.id).await,current,
            "Dirty local sources do not block readiness of the authoritative private cache");
        assert_eq!(tip(&b_path, "HEAD").unwrap(), base);
        assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
        let cache = repo(&b_root, p.id);
        let pinned = format!("refs/factory/commits/{published}");
        assert_eq!(tip(&cache,&pinned).as_deref(),Some(published.as_str()));
        // A missing private-cache pin is retried without altering local files.
        git(&cache, &["update-ref", "-d", &pinned]).unwrap();
        let lock = cache.join(format!("{pinned}.lock"));
        fs::create_dir_all(lock.parent().unwrap()).unwrap();
        fs::write(&lock, "").unwrap();
        let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
        assert!(project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap_err().to_string().contains("Git-Cache"));
        let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
        assert_eq!(status(b.id).await.blocked,1);
        assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
        fs::remove_file(lock).unwrap();
        project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
        assert_eq!(tip(&b_path, "HEAD").unwrap(), base);
        assert_eq!(tip(&cache, &pinned).as_deref(), Some(published.as_str()));
        let recovered = client.sync_projects(b.id, b_reg).await.unwrap().remove(0).state;
        assert!(recovered.blocked.is_empty() && recovered.repairs.is_empty());
        assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
        for _ in 0..2 {
            let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
            project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
            assert_eq!(status(b.id).await, current);
        }
        assert_eq!(fs::read_to_string(&notes).unwrap(), "untracked draft\n");
        assert!(client.sync_ack(b.id,p.id,&wire::Input {registration:b_reg,source:String::new(),
            oid:base.clone(),error:None}).await.is_err(),"Old cache receipts remain fenced");
        assert_eq!(status(b.id).await, current);

        // Local commits are not silently offered, merged or reset by cache sync.
        let left = commit_file(&a_path, "left", "a\n");
        let right = commit_file(&b_path, "right", "b\n");
        for (runner, reg, workspace) in [(a.id, a_reg, &a_root), (b.id, b_reg, &b_root),
            (a.id, a_reg, &a_root)] {
            let spec = client.sync_projects(runner, reg).await.unwrap().remove(0);
            project(&client, runner, workspace, reg, spec, &workspace.join("runner.db")).await.unwrap();
        }
        let state=client.sync_projects(a.id,a_reg).await.unwrap().remove(0).state;
        assert_eq!(state.head.as_deref(),Some(published.as_str()));
        assert!(state.conflict.is_empty() && state.blocked.is_empty());
        assert_eq!(tip(&a_path,"HEAD").unwrap(),left);
        assert_eq!(tip(&b_path, "HEAD").unwrap(), right);
        assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(),"draft\n");
        for workspace in [&a_root,&b_root] {
            assert_eq!(tip(&repo(workspace,p.id),APPLIED).as_deref(),Some(published.as_str()));
        }
        let legacy = root.join("private-publication");
        git_bulk(&root, &["clone", "--", &git_path(&a_path).unwrap(), &git_path(&legacy).unwrap()]).unwrap();
        git(&legacy, &["config", "user.name", "Test"]).unwrap();
        git(&legacy, &["config", "user.email", "test@example.com"]).unwrap();
        let private = commit_file(&legacy, "legacy-result", "not in any configured source\n");
        assert!(confirm_commit(&client,a.id,&a_root,a_reg,p.id,&private,Some(&legacy),
            &a_root.join("runner.db")).await.is_err(),"Private publications require explicit integration too");
        let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
        project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
        assert_eq!(tip(&a_path, "HEAD").unwrap(), left);
        assert_eq!(tip(&b_path, "HEAD").unwrap(), right);
        heartbeats.abort();
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn project_sync_large_first_import_starts_intent_on_confirmed_commit() {
        use factory_protocol::*;
        use std::{io::Write, sync::{Arc, atomic::{AtomicU64, Ordering}}, time::Duration};

        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        git(&source, &["init", "-b", "main"]).unwrap();
        git(&source, &["config", "user.name", "Test"]).unwrap();
        git(&source, &["config", "user.email", "test@example.com"]).unwrap();
        // Reproducible, effectively incompressible content: test the packed size, not the checkout size.
        let mut blob = fs::File::create(source.join("payload.bin")).unwrap();
        let mut block = vec![0; 1024 * 1024];
        let mut seed = 0x1234_5678_9abc_def0_u64;
        for _ in 0..65 {
            for word in block.chunks_exact_mut(8) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                word.copy_from_slice(&seed.to_le_bytes());
            }
            blob.write_all(&block).unwrap();
        }
        drop(blob);
        git_bulk(&source, &["add", "payload.bin"]).unwrap();
        git(&source, &["commit", "-m", "Large basis"]).unwrap();
        let oid = tip(&source, "HEAD").unwrap();
        let (_pack_dir, pack) = bundle(&source, &oid, None).unwrap();
        assert!(fs::metadata(&pack).unwrap().len() > CHECKPOINT_BUNDLE_LIMIT as u64);

        let store = factoryd::store::Store::open_test(&root.join("server.db")).unwrap();
        let p = store.create_project(CreateProject {
            request_id: RequestId::new(), name: "Large bundle".into(), key: None, logo: None,
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
        }).unwrap();
        store.update_profile(p.id, UpdateProfile {
            request_id: RequestId::new(), expected_revision: p.revision,
            profile: ExecutionProfile { provider_id: "openai".into(), model_id: "test".into(), ..Default::default() },
        }).unwrap();

        let token = "test-project-sync-token-at-least-32-characters";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let downloaded = Arc::new(AtomicU64::new(0));
        let observed = downloaded.clone();
        let router = factoryd::router(token, store.clone()).layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let observed = observed.clone();
                async move {
                    let is_bundle = request.method() == axum::http::Method::GET
                        && request.uri().path().contains("/project-sync/");
                    let response = next.run(request).await;
                    if is_bundle && response.status().is_success() {
                        let len = response.headers()[axum::http::header::CONTENT_LENGTH].to_str().unwrap().parse().unwrap();
                        observed.store(len, Ordering::Relaxed);
                    }
                    response
                }
            },
        ));
        let server = tokio::spawn(async move {
            axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap();
        });
        let client = FactoryClient::new(&url, token).unwrap();
        let registration = |name: &str| RegisterRunner {
            id: RunnerId::new(), instance_id: InstanceId::new(), name: name.into(),
            location: RunnerLocation::Local, version: env!("CARGO_PKG_VERSION").into(),
            capabilities: crate::registration_capabilities(false).into_iter()
                .chain([REVIEWED_PUBLICATION_CAPABILITY.to_owned()]).collect(),
            opencode: OpenCodeStatus::Ready { version: "test".into() },
        };
        let upstream = registration("Source runner");
        let upstream_reg = client.register(&upstream).await.unwrap().registration_id;
        client.sync_projects(upstream.id, upstream_reg).await.unwrap();
        client.sync_offer(upstream.id, p.id, &wire::Input {
            registration: upstream_reg, source: "cache".into(), oid: oid.clone(), error: None,
        }, Some(&pack)).await.unwrap();
        let confirmed = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let spec = client.sync_projects(upstream.id, upstream_reg).await.unwrap().remove(0);
                if spec.state.head.is_some() { break spec.state.head; }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }).await.unwrap();
        assert_eq!(confirmed.as_deref(), Some(oid.as_str()));

        let new = registration("Fresh runner");
        let reg = client.register(&new).await.unwrap().registration_id;
        let workspace_root = root.join("fresh-workspaces");
        assert!(!repo(&workspace_root, p.id).exists());
        store.set_scheduler(p.id, SetScheduler {
            request_id: RequestId::new(), expected_revision: Revision(0), enabled: true,
            runner_ids: vec![upstream.id], max_parallel: 1,
        }).unwrap();
        let ticket = store.create_ticket(CreateTicket {
            request_id: RequestId::new(), project_id: p.id, title: "New intent".into(),
            description: "Implement a change".into(), acceptance_criteria: "Use the confirmed basis".into(), priority: 1,
        }).unwrap();
        assert_eq!(ticket.status,TicketState::Backlog);
        store.scheduler_tick().unwrap();
        assert!(store.snapshot().unwrap().commands.is_empty());

        let spec = client.sync_projects(new.id, reg).await.unwrap().remove(0);
        let journal = crate::journal::Journal::open(&root.join("runner.db"), &url, new.id).unwrap();
        project(&client, new.id, &workspace_root, reg, spec, &root.join("runner.db")).await.unwrap();
        assert!(downloaded.load(Ordering::Relaxed) > CHECKPOINT_BUNDLE_LIMIT as u64);
        assert_eq!(tip(&repo(&workspace_root, p.id), APPLIED).as_deref(), Some(oid.as_str()));
        store.scheduler_tick().unwrap();
        let next = |command: &RunnerCommand| AckCommand {
            request_id: RequestId::new(), ownership_epoch: command.ownership_epoch,
        };
        let prepare = client.pending(new.id, reg).await.unwrap().into_iter().next()
            .expect("Fresh runner should receive workspace preparation after syncing");
        assert_eq!(prepare.kind, CommandKind::PrepareWorkspace);
        let accepted = client.acknowledge(new.id, reg, prepare.id, &next(&prepare)).await.unwrap();
        let result = crate::workspace::prepare(&journal, &accepted, None, &workspace_root);
        let CommandOutput::Workspace { workspace } = &result else { panic!("Workspace preparation failed: {result:?}"); };
        assert_eq!(workspace.base_commit, oid);
        assert_eq!(tip(Path::new(&workspace.path), "HEAD").as_deref(), Some(oid.as_str()));
        client.command_result(new.id, reg, prepare.id, &CommandResult {
            request_id: RequestId::new(), ownership_epoch: prepare.ownership_epoch, result,
        }).await.unwrap();
        store.scheduler_tick().unwrap();
        let run = client.pending(new.id, reg).await.unwrap().into_iter().next()
            .expect("Fresh runner should receive the first agent command after preparing the workspace");
        assert_eq!(run.kind, CommandKind::RunAgent);
        assert_eq!(run.stream_id, prepare.stream_id);
        assert_eq!(run.workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
            .and_then(|setup| sync_commit(&setup.repository_source)), Some(oid.as_str()));
        let run = client.acknowledge(new.id, reg, run.id, &next(&run)).await.unwrap();
        assert_eq!(run.state, CommandState::Accepted);
        client.observe_agent(new.id, reg, run.id, &ObserveAgent {
            ownership_epoch: run.ownership_epoch,
            progress: AgentProgress {
                session_id: run.session_id(), message_id: agent_message_id(run.id),
                phase: AgentPhase::Starting, summary: AGENT_START_GRANT.into(),
            },
        }).await.unwrap();
        server.abort();
    }

    #[test]
    fn chosen_revision_updates_clean_checkout_only_and_retains_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let path = root.join("local");
        fs::create_dir(&path).unwrap();
        git(&path, &["init", "-b", "main"]).unwrap();
        git(&path, &["config", "user.name", "Test"]).unwrap();
        git(&path, &["config", "user.email", "test@example.com"]).unwrap();
        git(&path, &["commit", "--allow-empty", "-m", "base"]).unwrap();
        let base = tip(&path, "HEAD").unwrap();
        fs::write(path.join("file"), "local").unwrap();
        git(&path, &["add", "file"]).unwrap();
        git(&path, &["commit", "-m", "local"]).unwrap();
        let local = tip(&path, "HEAD").unwrap();
        let cache = root.join("cache");
        init(&cache, &base).unwrap();
        fetch(&cache, &path, &format!("{base}:refs/heads/main")).unwrap();
        let tree = git(&cache, &["rev-parse", "refs/heads/main^{tree}"]).unwrap();
        let selected = git_env(&cache, &["commit-tree", &tree, "-p", &base, "-m", "other"], &[
            ("GIT_AUTHOR_NAME", "Test"), ("GIT_AUTHOR_EMAIL", "test@example.com"),
            ("GIT_COMMITTER_NAME", "Test"), ("GIT_COMMITTER_EMAIL", "test@example.com"),
        ]).unwrap();
        git(&cache, &["update-ref", "refs/heads/main", &selected]).unwrap();
        let (_dir, pack) = bundle(&cache, &selected, Some(&base)).unwrap();
        assert!(fs::metadata(pack).unwrap().len() > 0);
        assert!(align(&path, &cache, "main", &selected, None).is_err());
        assert_eq!(tip(&path, "HEAD").as_deref(), Some(local.as_str()));
        fs::write(path.join("file"), "dirty").unwrap();
        assert!(align(&path, &cache, "main", &selected, Some(&local)).is_err());
        assert_eq!(fs::read_to_string(path.join("file")).unwrap(), "dirty");
        fs::write(path.join("file"), "local").unwrap();
        align(&path, &cache, "main", &selected, Some(&local)).unwrap();
        assert_eq!(tip(&path, "HEAD").as_deref(), Some(selected.as_str()));
        assert_eq!(tip(&path, &format!("refs/yoloforge/sync-backups/{local}")).as_deref(), Some(local.as_str()));
        assert!(!path.join("file").exists());
    }
}

async fn report_busy_checkout(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    project: ProjectId, mut report: wire::TargetReport) -> Result<()> {
    report.phase=wire::TargetPhase::Unavailable;
    report.auto_submit_at_ms=None;
    client.runner_checkout_failure(runner,reg,project,report,
        "Checkout-Sperre belegt; wartet auf den laufenden lokalen Sync-Vorgang. Automatischer Neuversuch folgt.".into()).await?;
    Ok(())
}

pub(crate) async fn maintain(client: &FactoryClient, args: &Args, reg: RegistrationId, journal: &Path) {
    loop {
        match run(client, args, reg, journal).await {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Projekt-Sync fehlgeschlagen; automatischer Neuversuch folgt: {error:#}");
                report_worker_failure(client, args, reg, &error).await;
            }
        }
        // The enclosing connection task cancels this wait when the heartbeat
        // goes offline. Only failed attempts retry; idle keepalives never run Git.
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

async fn run(client: &FactoryClient, args: &Args, reg: RegistrationId, journal: &Path) -> Result<()> {
    let configured = args.workspace_root.as_deref().context("Workspace root missing")?;
    fs::create_dir_all(configured)?;
    let root = fs::canonicalize(configured)?;
    // Capture the cursor before the initial check; changes during that check
    // are returned immediately by the next event request.
    let mut cursor = client.sync_event(None, Some((args.id,reg))).await.map_err(sync_event_error)?;
    let changed = std::sync::Arc::new(tokio::sync::Notify::new());
    let wake = changed.clone();
    let mut watcher = factory_platform::file_changes::FileChanges::new(move ||wake.notify_one())?;
    let mut quiet = std::collections::BTreeMap::<ProjectId, factory_platform::checkout::QuietPeriod>::new();
    let mut retries = std::collections::BTreeMap::<ProjectId,std::time::Instant>::new();
    loop {
        let projects = client.sync_projects(args.id, reg).await?;
        let requests = client.runner_checkouts(args.id, reg).await?;
        let mut paths = Vec::new();
        for project in &projects {
            paths.push(root.join(".project-main").join(project.id.to_string()));
            paths.extend(project.local.iter().chain(&project.personal).map(PathBuf::from));
            if project.legacy.is_some() {
                if let Some(path) = tokio::task::block_in_place(||legacy(&root, project, args.id, journal, client.base_url()))? {
                    paths.push(path);
                }
            }
        }
        watcher.update(paths)?;
        watcher.check()?;
        let mut next_wake = None;
        for p in projects {
            let id = p.id;
            let checkout_state = wire::CheckoutState { head:p.state.head.clone(),branch:p.branch.clone(),
                conflicted:!p.state.conflict.is_empty() };
            let can_complete=checkout_state.head.is_some() && !checkout_state.conflicted;
            if let Err(error) = project(client, args.id, &root, reg, p, journal).await { eprintln!("Projekt-Sync {id}: {error:#}"); }
            let path=root.join(".project-main").join(id.to_string());
            let previous=requests.iter().find(|row|row.project==id);
            if !path.try_exists()? {
                if let Some(previous)=previous {
                    let mut report=previous.report.clone();
                    report.phase=wire::TargetPhase::Unavailable;
                    report.auto_submit_at_ms=None;
                    client.runner_checkout_failure(args.id,reg,id,report,
                        "Runner-Projekt-Checkout fehlt; wartet auf Wiederherstellung des Projektordners.".into()).await?;
                }
                continue;
            }
            if let Some(due)=retries.get(&id).copied().filter(|due|*due>std::time::Instant::now()) {
                next_wake=Some(next_wake.map_or(due,|old:std::time::Instant|old.min(due)));
                continue;
            }
            retries.remove(&id);
            let path=path.to_str().context("Runner checkout path is not UTF-8")?;
            let request=previous.and_then(|row|row.request);
            let gate=quiet.entry(id).or_default();
            let mut report=wire::TargetReport {name:args.name.clone(),path:path.into(),commit:None,
                phase:wire::TargetPhase::Waiting,auto_submit_at_ms:None};
            let validated=tokio::task::block_in_place(|| -> Result<()> {
                let path=Path::new(path);
                let parent=path.parent().context("Runner main parent missing")?;
                ensure!(path.canonicalize()?==path && parent.canonicalize()?==parent,
                    "Runner-Projekt-Checkout wurde durch einen Link ersetzt; ursprünglichen Projektordner wiederherstellen");
                local_path(report.path.as_str())?;
                Ok(())
            });
            let result=match validated {
                Ok(())=>client.synchronize_checkout(id,path,false,checkout_state,wire::QuietOwner::Runner(args.id,reg),
                    &mut report,gate,request.is_some(), |_|{}).await,
                Err(error)=>Err(error),
            };
            match result {
                Ok(true)=>{
                    client.checkout_report(id,wire::QuietOwner::Runner(args.id,reg),&report).await?;
                    if let Some(request)=request.filter(|_|can_complete) {
                        client.finish_runner_checkout(args.id,reg,id,request).await?;
                    }
                    if let Some(due)=gate.wake_at().filter(|due|*due>std::time::Instant::now()) {
                        next_wake=Some(next_wake.map_or(due,|old:std::time::Instant|old.min(due)));
                    }
                },
                Ok(false)=>{
                    // A specific operation owns the checkout; retry only this
                    // outstanding attempt, never poll idle checkouts.
                    report_busy_checkout(client,args.id,reg,id,report).await?;
                    let due=std::time::Instant::now()+std::time::Duration::from_secs(3);
                    retries.insert(id,due);
                    next_wake=Some(next_wake.map_or(due,|old:std::time::Instant|old.min(due)));
                },
                Err(error)=>{
                    report.phase=wire::TargetPhase::Unavailable;
                    report.auto_submit_at_ms=None;
                    client.runner_checkout_failure(args.id,reg,id,report,format!("{error:#}")).await?;
                    eprintln!("Runner-Arbeitsstand {id}: {error:#}");
                    let due=std::time::Instant::now()+std::time::Duration::from_secs(3);
                    retries.insert(id,due);
                    next_wake=Some(next_wake.map_or(due,|old:std::time::Instant|old.min(due)));
                },
            }
        }
        step_external(client, args, reg).await?;
        check_personal_path(client, args, reg).await;
        tokio::select! {
            _ = changed.notified() => {},
            next = client.wait_sync_event(cursor, Some((args.id,reg))) => { cursor = next.map_err(sync_event_error)?; },
            _ = async {
                if let Some(due)=next_wake {tokio::time::sleep_until(due.into()).await;}
                else {std::future::pending::<()>().await;}
            } => {},
        }
    }
}

fn sync_event_error(error: factory_protocol::client::ClientError) -> anyhow::Error {
    let missing = matches!(&error, factory_protocol::client::ClientError::Http {
        status: reqwest::StatusCode::NOT_FOUND,
        code: None | Some(factory_protocol::ErrorCode::NotFound), ..
    });
    let error = anyhow::Error::new(error);
    if missing {
        error.context("Factory-Endpunkt /v1/runners/{id}/sync-events fehlt. Factory-Server auf den zum Runner passenden Stand aktualisieren")
    } else {
        error.context("Factory-Änderungsereignisse für den Projekt-Sync konnten nicht empfangen werden")
    }
}

pub(crate) async fn step_external(client: &FactoryClient, args: &Args, reg: RegistrationId) -> Result<()> {
    let root = fs::canonicalize(args.workspace_root.as_deref().context("Workspace root missing")?)?;
    let mut jobs = tokio::task::JoinSet::new();
    for mut project in client.sync_projects(args.id, reg).await? {
        let Some(url) = project.external.take() else { continue; };
        if jobs.len() >= 4 { jobs.join_next().await; }
        let (client, root, runner) = (client.clone(), root.clone(), args.id);
        jobs.spawn(async move {
            let result = async {
                let reference = format!("refs/heads/{}", project.branch);
                if let Some((_tmp, path, oid)) = tokio::task::block_in_place(|| {
                    external(&root, &url, &reference, project.state.observed.get("external").map(String::as_str))
                })? {
                    offer(&client, runner, reg, &mut project, "external".into(), "external".into(), &path, oid).await?;
                }
                Ok::<_, anyhow::Error>(())
            }.await;
            if let Err(error) = result {
                eprintln!("Externe Git-Quelle für {} nicht verfügbar: {error:#}", project.id);
            }
        });
    }
    while jobs.join_next().await.is_some() {}
    Ok(())
}
