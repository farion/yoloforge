use super::*;

pub(in super::super) fn save_project(tx: &Transaction<'_>, project: &Project) -> Result<()> {
    // Unknown native config must not be hidden in a generic value/blob table.
    // Existing unsupported values must stop migration before changing sources.
    let harness = super::super::harness_storage::parse(
        project.setup.as_ref().and_then(|s| s.harness.as_ref()),
    )?;
    let harness_enabled = harness.is_some();
    let logo = project
        .logo
        .as_ref()
        .map(|logo| logo.png_bytes().map_err(StoreError::Invalid))
        .transpose()?;
    let logo_digest = logo
        .as_ref()
        .map(|bytes| format!("{:x}", Sha256::digest(bytes)));
    if let (Some(digest), Some(bytes)) = (&logo_digest, &logo) {
        tx.execute(
            "INSERT INTO input_blobs(digest,content) VALUES($1,$2) ON CONFLICT(digest) DO NOTHING",
            params![digest, bytes],
        )?;
    }
    // Historical migrations must round-trip the original record before schema
    // 129 retires this field. Current schemas only permit Automatic.
    let (mapping_kind, mapping_runner) = match project.runner_mapping {
        None => (None, None),
        Some(ProjectRunnerMapping::Automatic) => (Some("automatic"), None),
        Some(ProjectRunnerMapping::Runner(runner)) => (Some("runner"), Some(runner.to_string())),
    };
    if tx.execute("INSERT INTO projects(id,revision,key,name,repository,base_branch,created_ms,deleted,
        paused,max_sessions,mapping_kind,mapping_runner,logo_digest,profile_toolchain,
        profile_start_command,profile_test_command,profile_provider_id,profile_model_id,
        context_tokenizer,context_knowledge_tokens,cross_project_logs)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)
        ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision,key=EXCLUDED.key,name=EXCLUDED.name,
            repository=EXCLUDED.repository,base_branch=EXCLUDED.base_branch,created_ms=EXCLUDED.created_ms,
            deleted=EXCLUDED.deleted,paused=EXCLUDED.paused,max_sessions=EXCLUDED.max_sessions,
            mapping_kind=EXCLUDED.mapping_kind,mapping_runner=EXCLUDED.mapping_runner,logo_digest=EXCLUDED.logo_digest,
            profile_toolchain=EXCLUDED.profile_toolchain,profile_start_command=EXCLUDED.profile_start_command,
            profile_test_command=EXCLUDED.profile_test_command,profile_provider_id=EXCLUDED.profile_provider_id,
            profile_model_id=EXCLUDED.profile_model_id,context_tokenizer=EXCLUDED.context_tokenizer,
            context_knowledge_tokens=EXCLUDED.context_knowledge_tokens,cross_project_logs=EXCLUDED.cross_project_logs
        WHERE projects.revision=EXCLUDED.revision-1",
        params![project.id.to_string(),project.revision.0,project.key,project.name,project.repository,
            project.base_branch,project.created_unix_ms,project.deleted,project.paused,project.max_sessions,
            mapping_kind,mapping_runner,logo_digest,project.profile.toolchain,project.profile.start_command,
            project.profile.test_command,project.profile.provider_id,project.profile.model_id,
            project.profile.context_planning.as_ref().map(|c|tokenizer(c.tokenizer)),
            project.profile.context_planning.as_ref().map(|c|c.knowledge_tokens),project.cross_project_logs])?!=1 {return Err(StoreError::WorkConflict);}
    tx.execute(
        "DELETE FROM project_runner_bindings WHERE project_id=$1",
        [project.id.to_string()],
    )?;
    tx.execute(
        "UPDATE projects SET profile_reasoning_variant=$2 WHERE id=$1",
        params![project.id.to_string(), project.profile.reasoning_variant],
    )?;
    for (runner, location) in &project.runner_bindings {
        tx.execute("INSERT INTO project_runner_bindings(project_id,runner_id,repository_path,service_registration)
            VALUES($1,$2,$3,$4)",params![project.id.to_string(),runner.to_string(),
            location.repository_path,location.service_registration])?;
    }
    tx.execute(
        "DELETE FROM project_mirrors WHERE project_id=$1",
        [project.id.to_string()],
    )?;
    for (runner, mirror) in &project.mirrors {
        tx.execute(
            "INSERT INTO project_mirrors(project_id,runner_id,path) VALUES($1,$2,$3)",
            params![project.id.to_string(), runner.to_string(), mirror.path],
        )?;
    }
    tx.execute(
        "DELETE FROM project_setups WHERE project_id=$1",
        [project.id.to_string()],
    )?;
    if let Some(setup) = &project.setup {
        tx.execute(
            "INSERT INTO project_setups(project_id,runner_id,repository_source,repository_path,
            service_registration,harness_enabled) VALUES($1,$2,$3,$4,$5,$6)",
            params![
                project.id.to_string(),
                setup.runner_id.to_string(),
                setup.repository_source,
                setup.repository_path,
                setup.service_registration,
                harness_enabled
            ],
        )?;
        super::super::harness_storage::save(
            tx,
            super::super::harness_storage::Owner::Project,
            &project.id.to_string(),
            harness.as_ref(),
        )?;
    }
    Ok(())
}

pub(in super::super) fn load_project(db: &Connection, project: ProjectId) -> Result<Project> {
    query_projects(db, "WHERE NOT p.deleted AND p.id=$1", [project.to_string()])?
        .pop()
        .ok_or(StoreError::NotFound)
}

/// The caller supplies only static SQL structure and bound values. Fetch all
/// relationships for exactly the selected projects, not one query per record.
pub(in super::super) fn query_projects(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<Vec<Project>> {
    let columns="p.id,p.revision,p.key,p.name,p.repository,p.base_branch,p.created_ms,p.deleted,p.paused,
        p.max_sessions,p.mapping_kind,p.mapping_runner,p.profile_toolchain,p.profile_start_command,p.profile_test_command,
        p.profile_provider_id,p.profile_model_id,p.context_tokenizer,p.context_knowledge_tokens,
        p.profile_reasoning_variant,p.cross_project_logs,b.content AS logo_bytes";
    let mut statement = db.prepare(&format!(
        "SELECT {columns}
        FROM projects p LEFT JOIN input_blobs b ON b.digest=p.logo_digest {suffix}"
    ))?;
    let mut projects = statement
        .query_map(values, |r| {
            let mapping = match r.get::<_, Option<String>>("mapping_kind")?.as_deref() {
                None => None,
                Some("automatic") => Some(ProjectRunnerMapping::Automatic),
                Some("runner") => Some(ProjectRunnerMapping::Runner(
                    r.get::<_, String>("mapping_runner")?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                )),
                _ => return Err(pg::Error::Conversion),
            };
            let context_planning = match r.get::<_, Option<String>>("context_tokenizer")? {
                Some(kind) => Some(ContextPlanning {
                    tokenizer: read_tokenizer(&kind)?,
                    knowledge_tokens: r.get("context_knowledge_tokens")?,
                }),
                None => None,
            };
            Ok(Project {
                id: r
                    .get::<_, String>("id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                revision: Revision(r.get("revision")?),
                key: r.get("key")?,
                name: r.get("name")?,
                repository: r.get("repository")?,
                base_branch: r.get("base_branch")?,
                created_unix_ms: r.get("created_ms")?,
                deleted: r.get("deleted")?,
                paused: r.get("paused")?,
                max_sessions: r.get("max_sessions")?,
                cross_project_logs: r.get("cross_project_logs")?,
                runner_mapping: mapping,
                logo: r
                    .get::<_, Option<Vec<u8>>>("logo_bytes")?
                    .map(|bytes| ProjectLogo {
                        png_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                    }),
                runner_bindings: Default::default(),
                mirrors: Default::default(),
                setup: None,
                profile: ExecutionProfile {
                    toolchain: r.get("profile_toolchain")?,
                    start_command: r.get("profile_start_command")?,
                    test_command: r.get("profile_test_command")?,
                    provider_id: r.get("profile_provider_id")?,
                    model_id: r.get("profile_model_id")?,
                    reasoning_variant: r.get("profile_reasoning_variant")?,
                    context_planning,
                },
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    if projects.is_empty() {
        return Ok(projects);
    }
    let positions = projects
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.to_string(), i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let placeholders = (1..=projects.len())
        .map(|i| format!("${i}"))
        .collect::<Vec<_>>()
        .join(",");
    let values = projects
        .iter()
        .map(|p| pg::ToValue::to_value(&p.id.to_string()))
        .collect::<Vec<_>>();
    let mut statement = db.prepare(
        &format!("SELECT project_id,runner_id,repository_path,service_registration
        FROM project_runner_bindings WHERE project_id IN ({placeholders}) ORDER BY project_id,runner_id"),
    )?;
    for row in statement.query_map(values.clone(), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })? {
        let (project, runner, path, registration) = row?;
        let value = &mut projects[*positions.get(&project).ok_or(StoreError::Internal)?];
        value.runner_bindings.insert(
            id(runner)?,
            ProjectLocation {
                repository_path: path,
                service_registration: registration,
            },
        );
    }
    let mut statement = db.prepare(&format!(
        "SELECT project_id,runner_id,path FROM project_mirrors WHERE project_id IN ({placeholders})
            ORDER BY project_id,runner_id"
    ))?;
    for row in statement.query_map(values.clone(), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (project, runner, path) = row?;
        let value = &mut projects[*positions.get(&project).ok_or(StoreError::Internal)?];
        value.mirrors.insert(id(runner)?, ProjectMirror { path });
    }
    let mut statement = db.prepare(&format!(
        "SELECT runner_id,repository_source,repository_path,service_registration,harness_enabled,
        project_id FROM project_setups WHERE project_id IN ({placeholders}) ORDER BY project_id"
    ))?;
    for row in statement.query_map(values, |r| {
        Ok((
            r.get::<_, String>(5)?,
            ProjectSetup {
                runner_id: r
                    .get::<_, String>(0)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                repository_source: r.get(1)?,
                repository_path: r.get(2)?,
                service_registration: r.get(3)?,
                harness: if r.get::<_, bool>(4)? {
                    Some(serde_json::Value::Object(Default::default()))
                } else {
                    None
                },
            },
        ))
    })? {
        let (project, setup) = row?;
        projects[*positions.get(&project).ok_or(StoreError::Internal)?].setup = Some(setup);
    }
    let mut harnesses = super::super::harness_storage::load(
        db,
        super::super::harness_storage::Owner::Project,
        projects.iter().map(|p| p.id.to_string()).collect(),
    )?;
    for project in &mut projects {
        if let Some(setup) = &mut project.setup {
            setup.harness = harnesses.remove(&project.id.to_string());
        }
    }
    Ok(projects)
}
