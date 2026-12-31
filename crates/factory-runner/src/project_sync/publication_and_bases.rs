/// Fetch only a missing Runner base. Personal checkouts and project publication
/// are not part of Chat provisioning. Existing main work never gets refreshed.
pub(crate) async fn ensure_chat_repository(
    client: &FactoryClient,
    reg: RegistrationId,
    journal: &crate::journal::Journal,
    command: &RunnerCommand,
    root: &Path,
) -> Result<()> {
    let spec = command
        .workspace_spec
        .as_ref()
        .context("Chat project identity missing")?;
    let reference = format!("refs/heads/{}", spec.base_branch);
    let available = tokio::task::block_in_place(|| -> Result<bool> {
        fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        if crate::paths::main(&root, spec.project_id)?.try_exists()? {
            crate::workspace::chat_workspace(journal, command, &root)?;
            return Ok(true);
        }
        if tip(&repo(&root, spec.project_id)?, &reference).is_some() {
            return Ok(true);
        }
        let legacy = crate::journal::Journal::repository_binding(
            &journal.db,
            &crate::paths::repositories(&root, spec.project_id)?,
        )?;
        Ok(legacy.is_some_and(|plan| plan.ready))
    })?;
    if available {
        return Ok(());
    }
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
            let created = git(
                &cache,
                &["update-ref", &reference, &head, &"0".repeat(head.len())],
            );
            if created.is_err() && tip(&cache, &reference).is_none() {
                created?;
            }
        }
        Ok(())
    })
}

/// A runner-private main is not proof of a Factory-wide publication.
pub(crate) async fn confirm_publication(
    client: &FactoryClient,
    args: &Args,
    reg: RegistrationId,
    journal: &crate::journal::Journal,
    record: &crate::journal::Record,
) -> Result<()> {
    let Some(spec) = record.command.workspace_spec.as_ref().filter(|spec| {
        spec.setup
            .as_ref()
            .is_some_and(|setup| managed_repository(&setup.repository_source))
    }) else {
        return Ok(());
    };
    let root = fs::canonicalize(
        args.workspace_root
            .as_deref()
            .context("Workspace root missing")?,
    )?;
    let (source, commit) = tokio::task::block_in_place(|| {
        crate::publication::publication_sync_source(journal, record.command.id)
    })?;
    confirm_commit(
        client,
        args.id,
        &root,
        reg,
        spec.project_id,
        &commit,
        Some(&source),
        journal.path(),
    )
    .await
}

pub(crate) async fn submit_reviewed(
    client: &FactoryClient,
    args: &Args,
    reg: RegistrationId,
    journal: &crate::journal::Journal,
    record: &crate::journal::Record,
) -> Result<Option<wire::Integration>> {
    let Some(spec) = record.command.workspace_spec.as_ref() else {
        return Ok(None);
    };
    let project = client
        .sync_projects(args.id, reg)
        .await?
        .into_iter()
        .find(|p| p.id == spec.project_id && p.authoritative)
        .context("Bestätigter Factory-Stand fehlt; die Projektquelle in Sync klären")?;
    let (input, repository) = tokio::task::block_in_place(|| -> Result<_> {
        let candidate = crate::publication::integration_candidate(journal, record, args)?;
        Ok((
            wire::IntentSubmission {
                oid: candidate.oid,
                command: record.command.id,
                epoch: record.command.ownership_epoch,
                base: candidate.resolution_base,
            },
            candidate.repository,
        ))
    })?;
    client
        .push_git_objects(
            project.id,
            Some((args.id, reg)),
            &repository,
            std::slice::from_ref(&input.oid),
        )
        .await?;
    Ok(Some(
        client
            .submit_git_integration(
                &format!("/v1/runners/{}/sync/{}/integrate", args.id, spec.project_id),
                Some(reg),
                &input,
            )
            .await?,
    ))
}

pub(crate) async fn fetch_personal_candidate(
    client: &FactoryClient,
    runner: RunnerId,
    reg: RegistrationId,
    command: &RunnerCommand,
    worktree: &Path,
) -> Result<()> {
    let Some((_, base, source)) = personal_merger(command) else {
        return Ok(());
    };
    let repo = tokio::task::block_in_place(|| crate::workspace::common_dir(worktree))?;
    fetch_integration_commit(client, runner, reg, command, &repo, base, None).await?;
    fetch_integration_commit(client, runner, reg, command, &repo, source, Some(base)).await
}

pub(crate) async fn fetch_integration_commit(
    client: &FactoryClient,
    runner: RunnerId,
    reg: RegistrationId,
    command: &RunnerCommand,
    repo: &Path,
    oid: &str,
    _from: Option<&str>,
) -> Result<()> {
    let project = command
        .workspace_spec
        .as_ref()
        .context("Integration workspace missing")?
        .project_id;
    if tokio::task::block_in_place(|| tip(repo, oid).is_none()) {
        client
            .fetch_git_commit(project, Some((runner, reg)), repo, oid)
            .await?;
    }
    tokio::task::block_in_place(|| pin_sync_commit(repo, oid))
}

/// Prepare the immutable command base, not the latest background-sync head.
/// Only adds objects and an OID ref to the private cache; never moves a branch,
/// marks a personal checkout synchronized, or changes an existing worktree.
pub(crate) async fn fetch_workspace_base(
    client: &FactoryClient,
    runner: RunnerId,
    reg: RegistrationId,
    command: &RunnerCommand,
    root: &Path,
) -> Result<()> {
    let Some((project, oid)) = workspace_base(command) else {
        return Ok(());
    };
    let cache = repo(root, project)?;
    tokio::task::block_in_place(|| init(&cache, oid)).with_context(|| {
        format!("Git-Cache für Projekt {project} konnte nicht vorbereitet werden")
    })?;
    fetch_integration_commit(client, runner, reg, command, &cache, oid, None)
        .await
        .with_context(|| {
            format!("Git-Basis {oid} für Projekt {project} konnte nicht bereitgestellt werden")
        })
}

fn workspace_base(command: &RunnerCommand) -> Option<(ProjectId, &str)> {
    if command.kind != CommandKind::PrepareWorkspace
        && !(command.kind == CommandKind::RunAgent
            && command
                .agent_spec
                .as_ref()
                .is_some_and(crate::agent::restartable_controller))
    {
        return None;
    }
    let spec = command.workspace_spec.as_ref()?;
    if spec.checkpoint.is_some() || spec.branch == factory_protocol::releases::AGENT_WORKSPACE {
        return None;
    }
    let oid = sync_commit(&spec.setup.as_ref()?.repository_source)?;
    Some((spec.project_id, oid))
}

async fn confirm_commit(
    client: &FactoryClient,
    runner: RunnerId,
    root: &Path,
    reg: RegistrationId,
    id: ProjectId,
    commit: &str,
    source: Option<&Path>,
    journal: &Path,
) -> Result<()> {
    let mut project_spec = client
        .sync_projects(runner, reg)
        .await?
        .into_iter()
        .find(|p| p.id == id)
        .context("Gemeinsamer Factory-Projektstand fehlt; Veröffentlichung wird erneut versucht")?;
    if let Some(source) = source {
        // Include legacy managed publications whose private repository is no
        // longer the configured source. The journal pins the exact result.
        offer(
            client,
            runner,
            reg,
            &mut project_spec,
            "cache".into(),
            format!("{runner}/cache"),
            source,
            commit.to_owned(),
        )
        .await?;
    }
    project(client, runner, root, reg, project_spec, journal).await?;
    let confirmed = client
        .sync_projects(runner, reg)
        .await?
        .into_iter()
        .find(|p| p.id == id)
        .and_then(|p| p.state.head)
        .context("Factory-main wurde noch nicht bestätigt")?;
    tokio::task::block_in_place(|| {
        git(
            &repo(root, id)?,
            &["merge-base", "--is-ancestor", commit, &confirmed],
        )
        .context(
            "Veröffentlichter Commit fehlt im gemeinsamen Factory-main; Übernahme erneut versuchen",
        )
    })?;
    Ok(())
}
