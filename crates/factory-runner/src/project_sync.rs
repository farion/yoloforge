use crate::{workspace::{git, git_bulk, git_checkout_root, git_env, git_network, git_path, CheckoutProbeFailure}, Args};
use anyhow::{Context, Result, ensure};
use factory_core::*;
use factory_protocol::{client::FactoryClient, project_sync as wire};
use sha2::{Digest, Sha256};
use std::{fs, path::{Path, PathBuf}};

#[cfg(test)]
#[path = "../tests/unit/runner_checkout_tests.rs"]
mod runner_checkout_tests;
#[cfg(test)]
#[path = "../tests/unit/sync_failure_recovery.rs"]
mod sync_failure_recovery;
#[cfg(test)]
#[path = "../tests/unit/sync_interruptions.rs"]
mod sync_interruptions;
#[cfg(test)]
#[path = "../tests/unit/runner_chat_sync_tests.rs"]
mod runner_chat_sync_tests;
#[cfg(test)]
#[path = "../tests/unit/checkout_recovery_flow.rs"]
mod checkout_recovery_flow;

// Only the legacy checkout-repair fixtures exercise this backup implementation.
#[cfg(test)]
#[path = "../tests/unit/sync_checkout.rs"]
mod checkout;
#[path = "sync_repair.rs"]
mod repair;

pub(crate) fn repo(root: &Path, id: ProjectId) -> Result<PathBuf> {
    Ok(crate::paths::group(root, ".project-sync").join(crate::paths::name(root, id)?))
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
        if crate::paths::main(&root, spec.project_id)?.try_exists()? {
            crate::workspace::chat_workspace(journal, command, &root)?;
            return Ok(true);
        }
        if tip(&repo(&root, spec.project_id)?, &reference).is_some() { return Ok(true); }
        let legacy = crate::journal::Journal::repository_binding(&journal.db,
            &crate::paths::repositories(&root,spec.project_id)?)?;
        Ok(legacy.is_some_and(|plan| plan.ready))
    })?;
    if available { return Ok(()); }
    let head = client.sync_projects(command.runner_id, reg).await?.into_iter()
        .find(|project| project.id == spec.project_id).and_then(|project| project.state.head)
        .context("Runner-Projektrepository fehlt und Factory-Projektstand ist noch nicht verfügbar; Projektsynchronisierung prüfen")?;
    let cache = tokio::task::block_in_place(|| -> Result<PathBuf> {
        let cache = repo(&root.canonicalize()?, spec.project_id)?;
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
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/project_sync/support/verify_synced_checkout.rs"));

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
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/project_sync/support/align.rs"));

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
    project: ProjectId, head: Option<String>, error: &anyhow::Error,
) -> Result<()> {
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
        registration: reg, source: String::new(), oid: head.unwrap_or_default(), error: Some(reason),
    }).await?;
    Ok(())
}

async fn project(client: &FactoryClient, runner: RunnerId, root: &Path, reg: RegistrationId, p: wire::Project, journal: &Path) -> Result<()> {
    let id = p.id;
    let head=p.state.head.clone();
    let result = project_inner(client, runner, root, reg, p, journal).await;
    if let Err(error) = &result {
        if !error.downcast_ref::<factory_protocol::client::ClientError>().is_some_and(|e|e.transient()) {
            if let Err(report) = report_failure(client, runner, reg, id, head, error).await {
                eprintln!("Projekt-Sync {id}: Blocker konnte nicht gemeldet werden: {report:#}");
            }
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

pub(crate) async fn submit_reviewed(client: &FactoryClient, args: &Args, reg: RegistrationId,
    journal: &crate::journal::Journal, record: &crate::journal::Record) -> Result<Option<wire::Integration>> {
    let Some(spec) = record.command.workspace_spec.as_ref() else { return Ok(None); };
    let project = client.sync_projects(args.id, reg).await?.into_iter().find(|p| p.id == spec.project_id && p.authoritative)
        .context("Bestätigter Factory-Stand fehlt; die Projektquelle in Sync klären")?;
    let (input, repository) = tokio::task::block_in_place(|| -> Result<_> {
        let candidate = crate::publication::integration_candidate(journal, record, args)?;
        Ok((wire::IntentSubmission { oid: candidate.oid, command: record.command.id,
            epoch: record.command.ownership_epoch, base: candidate.resolution_base }, candidate.repository))
    })?;
    client.push_git_objects(project.id,Some((args.id,reg)),&repository,std::slice::from_ref(&input.oid)).await?;
    Ok(Some(client.submit_git_integration(&format!("/v1/runners/{}/sync/{}/integrate", args.id, spec.project_id),
        Some(reg), &input).await?))
}

pub(crate) async fn fetch_personal_candidate(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    command: &RunnerCommand, worktree: &Path) -> Result<()> {
    let Some((_, base, source)) = personal_merger(command) else { return Ok(()); };
    let repo = tokio::task::block_in_place(|| crate::workspace::common_dir(worktree))?;
    fetch_integration_commit(client,runner,reg,command,&repo,base,None).await?;
    fetch_integration_commit(client, runner, reg, command, &repo, source, Some(base)).await
}

pub(crate) async fn fetch_integration_commit(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    command: &RunnerCommand, repo: &Path, oid: &str, _from: Option<&str>) -> Result<()> {
    let project = command.workspace_spec.as_ref().context("Integration workspace missing")?.project_id;
    if tokio::task::block_in_place(|| tip(repo, oid).is_none()) {
        client.fetch_git_commit(project,Some((runner,reg)),repo,oid).await?;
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
    let cache = repo(root, project)?;
    tokio::task::block_in_place(|| init(&cache, oid))
        .with_context(|| format!("Git-Cache für Projekt {project} konnte nicht vorbereitet werden"))?;
    fetch_integration_commit(client, runner, reg, command, &cache, oid, None).await
        .with_context(|| format!("Git-Basis {oid} für Projekt {project} konnte nicht bereitgestellt werden"))
}

fn workspace_base(command: &RunnerCommand) -> Option<(ProjectId, &str)> {
    if command.kind != CommandKind::PrepareWorkspace
        && !(command.kind == CommandKind::RunAgent
            && command.agent_spec.as_ref().is_some_and(crate::agent::restartable_controller))
    { return None; }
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
        git(&repo(root, id)?, &["merge-base", "--is-ancestor", commit, &confirmed])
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
    if p.state.head.as_ref()!=Some(&oid) && !p.state.observed.values().any(|known|known==&oid) {
        client.push_git_objects(p.id,Some((runner,reg)),path,std::slice::from_ref(&oid)).await?;
    }
    p.state = client.sync_offer(runner, p.id, &wire::Input { registration: reg, source, oid, error: None }).await?;
    Ok(())
}

fn external(root: &Path, id: ProjectId, url: &str, reference: &str, previous: Option<&str>) -> Result<Option<(PathBuf, String)>> {
    let opts = ["-c", "protocol.allow=never", "-c", "protocol.ssh.allow=always", "-c", "protocol.https.allow=always"];
    let remote = git_network(root, &[&opts[..], &["ls-remote", "--refs", "--", url, reference]].concat())?;
    let (oid, actual) = remote.split_once('\t').context("Externer Basisbranch fehlt")?;
    ensure!(valid_git_oid(oid) && actual == reference, "Ungültige externe Git-Referenz");
    if previous == Some(oid) { return Ok(None); }
    // Keep successfully fetched objects in the established project cache across
    // failed offers/restarts. Only the external tracking ref is touched.
    let path = repo(root,id)?;
    init(&path, oid)?;
    if tip(&path,"refs/factory/external").as_deref()==Some(oid) {
        return Ok(Some((path,oid.to_owned())));
    }
    git_network(&path, &[&opts[..], &["fetch", "--no-tags", "--no-write-fetch-head", "--", url, &format!("{reference}:refs/factory/external")]].concat())?;
    let fetched = tip(&path, "refs/factory/external").context("Externer Commit fehlt")?;
    Ok(Some((path, fetched)))
}

async fn project_inner(client: &FactoryClient, runner: RunnerId, root: &Path, reg: RegistrationId, mut p: wire::Project, journal: &Path) -> Result<()> {
    if let Some(request) = p.state.repairs.get(&runner.to_string()).copied() {
        let head = p.state.head.clone().context("Factory-Stand für Sync-Reparatur fehlt")?;
        return with_activity(client, runner, reg, p.id, &head,
            repair::apply(client, runner, root, reg, &p, request, &head, journal)).await;
    }
    let cache = repo(root, p.id)?;
    let reference = format!("refs/heads/{}", p.branch);
    let (current, applied) = tokio::task::block_in_place(|| (tip(&cache, &reference), tip(&cache, APPLIED)));
    if p.authoritative {
        let head = p.state.head.clone().context("Bestätigter Factory-Stand fehlt")?;
        tokio::task::block_in_place(||init(&cache,&head))?;
        let mut local_sources=p.local.iter().chain(&p.personal).cloned().collect::<Vec<_>>();
        local_sources.push(crate::paths::main(root, p.id)?.to_string_lossy().into_owned());
        let apply = apply_base(client, runner, reg, &p, &cache, &head, current.as_deref(), applied.as_deref(),&local_sources);
        let inactive=!tokio::task::block_in_place(||cache_branch_checked_out(&cache,&reference))?;
        if (inactive && current.as_deref() != Some(&head)) || applied.as_deref() != Some(&head) {
            with_activity(client, runner, reg, p.id, &head, apply).await?;
        } else { apply.await?; }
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
    cache: &Path, head: &str, current: Option<&str>, applied: Option<&str>, local_sources: &[String],
) -> Result<()> {
    let input = wire::Input { registration: reg, source: String::new(), oid: head.into(), error: None };
    let missing = tokio::task::block_in_place(|| -> Result<bool> {
        init(cache, head)?;
        Ok(tip(cache, head).is_none())
    })?;
    if missing && !factory_platform::checkout_local::fetch_confirmed(
        cache.to_str().context("Runner cache path is not UTF-8")?,local_sources,head) {
        client.fetch_git_commit(p.id,Some((runner,reg)),cache,head).await?;
    }
    tokio::task::block_in_place(|| -> Result<()> {
        pin_sync_commit(cache, head)?;
        align_cache(cache, &p.branch, head, current, applied, current)?;
        Ok(())
    })?;
    // A ready cache is not proof that the user's main was updated.
    client.sync_ack(runner, p.id, &input).await?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/project_sync/tests.rs"]
mod tests;

async fn report_busy_checkout(client: &FactoryClient, runner: RunnerId, reg: RegistrationId,
    project: ProjectId, mut report: wire::TargetReport) -> Result<()> {
    report.phase=wire::TargetPhase::Waiting;
    report.auto_submit_at_ms=None;
    client.checkout_report(project,wire::QuietOwner::Runner(runner,reg),&report).await?;
    Ok(())
}

#[path = "project_sync_workers.rs"]
mod workers;
pub(crate) use workers::maintain_with_turns;
#[cfg(test)]
pub(crate) use workers::maintain;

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

async fn step_external(client: &FactoryClient, runner: RunnerId, reg: RegistrationId, root: &Path,
    mut project: wire::Project) -> Result<()> {
    let Some(url)=project.external.take() else {return Ok(());};
    let reference=format!("refs/heads/{}",project.branch);
    if let Some((path,oid))=tokio::task::block_in_place(|| {
        external(root,project.id,&url,&reference,project.state.observed.get("external").map(String::as_str))
    })? {
        offer(client,runner,reg,&mut project,"external".into(),"external".into(),&path,oid).await?;
    }
    Ok(())
}
