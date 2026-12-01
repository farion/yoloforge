use crate::{workspace::{git, git_bulk, git_env, git_network, git_path}, Args};
use anyhow::{Context, Result, ensure};
use factory_core::*;
use factory_protocol::{client::FactoryClient, project_sync as wire};
use sha2::{Digest, Sha256};
use std::{fs, path::{Path, PathBuf}};

pub(crate) fn repo(root: &Path, id: ProjectId) -> PathBuf {
    root.join(".project-sync").join(id.to_string())
}

const APPLIED: &str = "refs/factory/synced-base";

fn init(path: &Path, oid: &str) -> Result<()> {
    fs::create_dir_all(path)?;
    ensure!(fs::canonicalize(path)? == path, "Factory sync repository path changed");
    if !path.join("HEAD").is_file() {
        ensure!(fs::read_dir(path)?.next().is_none(), "Factory sync path is occupied");
        git(path, &["init", "--bare", if oid.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" }])?;
    }
    ensure!(git(path, &["rev-parse", "--is-bare-repository"])? == "true", "Factory sync repository is not bare");
    Ok(())
}

fn tip(path: &Path, reference: &str) -> Option<String> {
    git(path, &["rev-parse", "--verify", &format!("{reference}^{{commit}}")]).ok().filter(|oid| valid_git_oid(oid))
}

fn fetch(path: &Path, source: &Path, spec: &str) -> Result<()> {
    git_bulk(path, &["-c", "protocol.file.allow=always", "fetch", "--no-tags", "--no-write-fetch-head", "--", &git_path(source)?, spec])?;
    Ok(())
}

fn bundle(path: &Path, oid: &str, base: Option<&str>) -> Result<(tempfile::TempDir, PathBuf)> {
    let reference = format!("refs/factory/offers/{oid}");
    let tmp = tempfile::tempdir()?;
    let root = fs::canonicalize(tmp.path())?;
    init(&root, oid)?;
    fetch(&root, path, &format!("{oid}:{reference}"))?;
    let pack = root.join("base.bundle");
    let filename = git_path(&pack)?;
    let mut args = vec!["bundle", "create", filename.as_ref(), &reference];
    let exclude;
    if let Some(base) = base.filter(|b| *b != oid && git(&root, &["merge-base", "--is-ancestor", b, oid]).is_ok()) {
        exclude = format!("^{base}");
        args.push(&exclude);
    }
    git_bulk(&root, &args)?;
    Ok((tmp, pack))
}

fn import(path: &Path, oid: &str, bundle: &Path) -> Result<()> {
    let name = git_path(bundle)?;
    ensure!(git(path, &["bundle", "list-heads", &name])? == format!("{oid} refs/factory/commits/{oid}"), "Unexpected project bundle tip");
    git_bulk(path, &["-c", "fetch.fsckObjects=true", "bundle", "unbundle", &name])?;
    ensure!(tip(path, oid).as_deref() == Some(oid), "Expected project commit missing");
    Ok(())
}

fn local_path(raw: &str) -> Result<PathBuf> {
    let path = Path::new(raw);
    ensure!(path.is_absolute() && fs::symlink_metadata(path)?.is_dir(), "Lokaler Projektordner fehlt oder ist ein Link");
    let path = fs::canonicalize(path)?;
    ensure!(fs::canonicalize(git(&path, &["rev-parse", "--show-toplevel"])?)? == path, "Lokaler Projektordner ist kein eigener Git-Checkout");
    Ok(path)
}

fn align(path: &Path, cache: &Path, branch: &str, oid: &str, replaced: Option<&str>) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    let Some(before) = tip(path, &reference) else { return Ok(()); };
    if before == oid { return Ok(()); }
    crate::publication::safe_checkout_filters(path)?;
    crate::publication::unchanged_target(path, branch, &before)?;
    fetch(path, cache, oid)?;
    if git(path, &["merge-base", "--is-ancestor", &before, oid]).is_ok() {
        git(path, &["-c", "merge.autoStash=false", "-c", "submodule.recurse=false", "merge", "--ff-only", "--no-overwrite-ignore", oid])?;
    } else if replaced == Some(before.as_str()) {
        git(path, &["update-ref", &format!("refs/yoloforge/sync-backups/{before}"), &before])?;
        crate::publication::unchanged_target(path, branch, &before)?;
        ensure!(git(path, &["ls-files", "--others", "--ignored", "--exclude-standard"])?.is_empty(),
            "Ignorierte Dateien vorhanden; lokalen Branch manuell angleichen");
        git(path, &["read-tree", "-m", "-u", &before, oid])?;
        git(path, &["update-ref", "-m", "Factory: gewählten Projektstand übernehmen", &reference, oid, &before])?;
    }
    Ok(())
}

fn legacy(root: &Path, p: &wire::Project, runner: RunnerId) -> Option<PathBuf> {
    crate::managed::resolve(&WorkspaceSpec {
        project_id: p.id, branch: String::new(), base_branch: p.branch.clone(), checkpoint: None, target_git: None,
        setup: Some(ProjectSetup { runner_id: runner, repository_source: p.legacy.as_ref()?.clone(), repository_path: String::new(),
            service_registration: String::new(), harness: None }),
    }, root).ok()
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
    p.state = client.sync_offer(runner, p.id, &wire::Input { registration: reg, source, oid },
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

async fn project(client: &FactoryClient, runner: RunnerId, root: &Path, reg: RegistrationId, mut p: wire::Project) -> Result<()> {
    let cache = repo(root, p.id);
    let reference = format!("refs/heads/{}", p.branch);
    let (current, applied) = tokio::task::block_in_place(|| (tip(&cache, &reference), tip(&cache, APPLIED)));
    if let Some(oid) = current.as_ref().filter(|oid| Some(*oid) != applied.as_ref()) {
        offer(client, runner, reg, &mut p, "cache".into(), format!("{runner}/cache"), &cache, oid.clone()).await?;
    }
    let old = tokio::task::block_in_place(|| legacy(root, &p, runner));
    if let Some(path) = old.as_ref() {
        if let Some(oid) = tokio::task::block_in_place(|| tip(path, &reference)) {
            offer(client, runner, reg, &mut p, "legacy".into(), format!("{runner}/legacy"), path, oid).await?;
        }
    }
    let mut locals = Vec::new();
    for (index, raw) in p.local.clone().iter().enumerate() {
        let key = format!("{runner}/local/{:x}", Sha256::digest(raw.as_bytes()));
        let Some(path) = tokio::task::block_in_place(|| local_path(raw).ok()) else { continue; };
        if let Some(oid) = tokio::task::block_in_place(|| tip(&path, &reference)) {
            offer(client, runner, reg, &mut p, format!("local-{index}"), key.clone(), &path, oid).await?;
        }
        locals.push((key, path));
    }
    if p.initialize && p.state.observed.is_empty() && old.is_none() && locals.is_empty() {
        let oid = tokio::task::block_in_place(|| seed(&cache))?;
        offer(client, runner, reg, &mut p, "cache".into(), format!("{runner}/cache"), &cache, oid).await?;
    }
    let Some(head) = p.state.head.clone() else { return Ok(()); };
    let input = wire::Input { registration: reg, source: String::new(), oid: head.clone() };
    let missing = tokio::task::block_in_place(|| -> Result<bool> {
        init(&cache, &head)?;
        Ok(tip(&cache, &head).is_none())
    })?;
    let bundle = if missing {
        let request = wire::Download { oid: head.clone(), from: applied.clone() };
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("base.bundle");
        client.sync_bundle(runner, reg, p.id, &request, &path).await?;
        Some((dir, path))
    } else { None };
    tokio::task::block_in_place(|| -> Result<()> {
        if let Some((_, path)) = &bundle { import(&cache, &head, path)?; }
        let old = current.as_deref().map(str::to_owned).unwrap_or_else(|| "0".repeat(head.len()));
        git(&cache, &["update-ref", &format!("refs/factory/commits/{head}"), &head])?;
        if current.as_deref() != Some(&head) || applied.as_deref() != Some(&head) {
            let parent = applied.as_deref().unwrap_or(&"0".repeat(head.len())).to_owned();
            let txn = format!("update {reference} {head} {old}\nupdate {APPLIED} {head} {parent}\n");
            crate::workspace::git_input(&cache, &["update-ref", "--stdin"], txn.as_bytes())?;
        }
        Ok(())
    })?;
    client.sync_ack(runner, p.id, &input).await?;
    for (key, path) in locals {
        if let Err(error) = tokio::task::block_in_place(|| align(&path, &cache, &p.branch, &head, p.state.replace.get(&key).map(String::as_str))) {
            eprintln!("Lokaler Projektordner für {} nicht angeglichen: {error:#}", p.id);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            registration: upstream_reg, source: "cache".into(), oid: oid.clone(),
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
        store.update_ticket(ticket.id, UpdateTicket {
            request_id: RequestId::new(), expected_revision: ticket.revision, status: Some(TicketState::Ready),
            title: None, description: None, acceptance_criteria: None, priority: None,
        }).unwrap();
        store.scheduler_tick().unwrap();
        assert!(store.snapshot().unwrap().commands.is_empty());

        let spec = client.sync_projects(new.id, reg).await.unwrap().remove(0);
        project(&client, new.id, &workspace_root, reg, spec).await.unwrap();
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
        let journal = crate::journal::Journal::open(&root.join("runner.db"), &url, new.id).unwrap();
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
        align(&path, &cache, "main", &selected, None).unwrap();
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

pub(crate) async fn step(client: &FactoryClient, args: &Args, reg: RegistrationId) -> Result<()> {
    let configured = args.workspace_root.as_deref().context("Workspace root missing")?;
    fs::create_dir_all(configured)?;
    let root = fs::canonicalize(configured)?;
    for p in client.sync_projects(args.id, reg).await? {
        let id = p.id;
        if let Err(error) = project(client, args.id, &root, reg, p).await { eprintln!("Projekt-Sync {id}: {error:#}"); }
    }
    Ok(())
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
