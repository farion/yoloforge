use super::*;

pub(in super::super) fn save_publication(db: &Connection, id: CommandId, p: &crate::publication::Plan, or_ignore: bool) -> Result<()> {
    let pv = p.checkout_preview.as_ref();
    let sql = if or_ignore {
        "INSERT OR IGNORE INTO publications(
            command_id,stream,epoch,target,repository,branch,parent,commit_oid,published,
            snapshot,merger_target,recovery_failed_at,recovery_reported,
            preview_original_index,preview_original_work,preview_staged,preview_unstaged
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)"
    } else {
        "INSERT INTO publications(
            command_id,stream,epoch,target,repository,branch,parent,commit_oid,published,
            snapshot,merger_target,recovery_failed_at,recovery_reported,
            preview_original_index,preview_original_work,preview_staged,preview_unstaged
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
         ON CONFLICT(command_id) DO UPDATE SET
            stream=excluded.stream,epoch=excluded.epoch,target=excluded.target,
            repository=excluded.repository,branch=excluded.branch,parent=excluded.parent,
            commit_oid=excluded.commit_oid,published=excluded.published,
            snapshot=excluded.snapshot,merger_target=excluded.merger_target,
            recovery_failed_at=excluded.recovery_failed_at,recovery_reported=excluded.recovery_reported,
            preview_original_index=excluded.preview_original_index,
            preview_original_work=excluded.preview_original_work,
            preview_staged=excluded.preview_staged,preview_unstaged=excluded.preview_unstaged"
    };
    db.execute(
        sql,
        params![
            id.to_string(),
            p.stream.to_string(),
            p.epoch.to_string(),
            p.target.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 target path"))?,
            p.repository.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 repository path"))?,
            p.branch,
            p.parent,
            p.commit,
            i64::from(p.published),
            p.snapshot,
            p.merger_target,
            p.recovery_failed_at,
            i64::from(p.recovery_reported),
            pv.map(|x| x.original_index.as_str()),
            pv.map(|x| x.original_work.as_str()),
            pv.map(|x| x.staged.as_str()),
            pv.map(|x| x.unstaged.as_str()),
        ],
    )?;
    Ok(())
}

pub(in super::super) fn load_publication_by_str(db: &Connection, id: &str) -> Result<Option<crate::publication::Plan>> {
    let mut stmt = db.prepare(
        "SELECT stream,epoch,target,repository,branch,parent,commit_oid,published,
            snapshot,merger_target,recovery_failed_at,recovery_reported,
            preview_original_index,preview_original_work,preview_staged,preview_unstaged
         FROM publications WHERE command_id=?1"
    )?;
    let mut rows = stmt.query([id])?;
    let Some(r) = rows.next()? else { return Ok(None); };
    let checkout_preview = match r.get::<_, Option<String>>(12)? {
        Some(original_index) => Some(crate::publication::LocalLayers {
            original_index,
            original_work: r.get(13)?,
            staged: r.get(14)?,
            unstaged: r.get(15)?,
        }),
        None => None,
    };
    Ok(Some(crate::publication::Plan {
        stream: r.get::<_, String>(0)?.parse()?,
        epoch: r.get::<_, String>(1)?.parse()?,
        target: PathBuf::from(r.get::<_, String>(2)?),
        repository: PathBuf::from(r.get::<_, String>(3)?),
        branch: r.get(4)?,
        parent: r.get(5)?,
        commit: r.get(6)?,
        published: r.get::<_, i64>(7)? != 0,
        snapshot: r.get(8)?,
        merger_target: r.get(9)?,
        recovery_failed_at: r.get(10)?,
        recovery_reported: r.get::<_, i64>(11)? != 0,
        checkout_preview,
    }))
}

pub(in super::super) fn save_target_git(db: &Transaction<'_>, key: &str, state: &crate::target_git::Execution) -> Result<()> {
    if schema_version(db)? < 19 {
        save_target_git_legacy(db, key, state)
    } else {
        save_target_git_v19(db, key, state)
    }
}

pub(in super::super) fn load_target_git(db: &Connection, key: &str) -> Result<Option<crate::target_git::Execution>> {
    if schema_version(db)? < 19 {
        load_target_git_legacy(db, key)
    } else {
        load_target_git_v19(db, key)
    }
}

pub(super) fn save_target_git_v19(db: &Transaction<'_>, key: &str, state: &crate::target_git::Execution) -> Result<()> {
    let previous=load_target_git_v19(db,key)?;
    ensure!(previous.as_ref().is_none_or(|old|old.spec==state.spec),
        "Pinned Git execution inputs changed; restore the original execution before retrying");
    let spec_id=super::super::command_inputs::save_workspace_spec(db,Some(key),&state.spec)?;
    let (pub_state, pub_baseline) = match &state.publication {
        crate::target_git::PushState::Unknown => ("unknown", None),
        crate::target_git::PushState::Fresh => ("fresh", None),
        crate::target_git::PushState::Retryable { baseline } => ("retryable", baseline.clone()),
        crate::target_git::PushState::Blocked => ("blocked", None),
    };
    db.execute(
        "INSERT INTO target_git_executions(
            id,path,before_oid,commit_oid,tag,push_remote,push_ref,push_url,expected,pub_state,pub_baseline,spec_id
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
         ON CONFLICT(id) DO UPDATE SET
            path=excluded.path,before_oid=excluded.before_oid,commit_oid=excluded.commit_oid,
            tag=excluded.tag,push_remote=excluded.push_remote,push_ref=excluded.push_ref,
            push_url=excluded.push_url,expected=excluded.expected,pub_state=excluded.pub_state,
            pub_baseline=excluded.pub_baseline,spec_id=excluded.spec_id",
        params![
            key,
            state.path.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 target_git path"))?,
            state.before,
            state.commit,
            state.tag,
            state.push.as_ref().map(|(r, _)| r.as_str()),
            state.push.as_ref().map(|(_, rf)| rf.as_str()),
            state.push_url,
            state.expected,
            pub_state,
            pub_baseline,
            spec_id,
        ],
    )?;
    Ok(())
}

pub(in super::super) fn load_target_git_v19(db: &Connection, key: &str) -> Result<Option<crate::target_git::Execution>> {
    let mut stmt = db.prepare(
        "SELECT path,before_oid,commit_oid,tag,push_remote,push_ref,push_url,expected,pub_state,pub_baseline,spec_id
         FROM target_git_executions WHERE id=?1"
    )?;
    let mut rows = stmt.query([key])?;
    let Some(r) = rows.next()? else { return Ok(None); };
    let push = match (r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?) {
        (Some(rem), Some(rf)) => Some((rem, rf)),
        _ => None,
    };
    let publication = match r.get::<_, String>(8)?.as_str() {
        "unknown" => crate::target_git::PushState::Unknown,
        "fresh" => crate::target_git::PushState::Fresh,
        "retryable" => crate::target_git::PushState::Retryable { baseline: r.get(9)? },
        "blocked" => crate::target_git::PushState::Blocked,
        other => anyhow::bail!("Unknown target_git pub_state {other}"),
    };
    let spec_id: String = r.get(10)?;
    let spec=super::super::command_inputs::load_workspace_spec(db,&spec_id)?.with_context(||
        format!("Git execution {key}: specification version {spec_id} is missing; restore the journal"))?;
    Ok(Some(crate::target_git::Execution {
        path: PathBuf::from(r.get::<_, String>(0)?),
        before: r.get(1)?,
        commit: r.get(2)?,
        tag: r.get(3)?,
        push,
        push_url: r.get(6)?,
        expected: r.get(7)?,
        publication,
        spec,
    }))
}

pub(in super::super) fn save_target_git_legacy(db: &Transaction<'_>, key: &str, state: &crate::target_git::Execution) -> Result<()> {
    let previous=load_target_git_legacy(db,key)?;
    ensure!(previous.as_ref().is_none_or(|old|old.spec==state.spec),
        "Pinned Git execution inputs changed; restore the original execution before retrying");
    let s = encode_spec(&state.spec)?;
    let (pub_state, pub_baseline) = match &state.publication {
        crate::target_git::PushState::Unknown => ("unknown", None),
        crate::target_git::PushState::Fresh => ("fresh", None),
        crate::target_git::PushState::Retryable { baseline } => ("retryable", baseline.clone()),
        crate::target_git::PushState::Blocked => ("blocked", None),
    };
    db.execute(
        "INSERT INTO target_git_executions(
            id,path,before_oid,commit_oid,tag,push_remote,push_ref,push_url,expected,pub_state,pub_baseline,
            project_id,branch,base_branch,checkpoint_command,checkpoint_commit,checkpoint_sha256,checkpoint_bytes,
            setup_runner,setup_source,setup_path,setup_registration,setup_harness_enabled,
            git_present,git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote
         ) VALUES (
            ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31
         ) ON CONFLICT(id) DO UPDATE SET
            path=excluded.path,before_oid=excluded.before_oid,commit_oid=excluded.commit_oid,
            tag=excluded.tag,push_remote=excluded.push_remote,push_ref=excluded.push_ref,
            push_url=excluded.push_url,expected=excluded.expected,pub_state=excluded.pub_state,
            pub_baseline=excluded.pub_baseline,project_id=excluded.project_id,
            branch=excluded.branch,base_branch=excluded.base_branch,
            checkpoint_command=excluded.checkpoint_command,checkpoint_commit=excluded.checkpoint_commit,
            checkpoint_sha256=excluded.checkpoint_sha256,checkpoint_bytes=excluded.checkpoint_bytes,
            setup_runner=excluded.setup_runner,setup_source=excluded.setup_source,
            setup_path=excluded.setup_path,setup_registration=excluded.setup_registration,
            setup_harness_enabled=excluded.setup_harness_enabled,git_present=excluded.git_present,
            git_resume=excluded.git_resume,git_commit=excluded.git_commit,
            git_commit_message=excluded.git_commit_message,git_tag_kind=excluded.git_tag_kind,
            git_tag_name=excluded.git_tag_name,git_push=excluded.git_push,git_remote=excluded.git_remote",
        params![
            key,
            state.path.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 target_git path"))?,
            state.before,
            state.commit,
            state.tag,
            state.push.as_ref().map(|(r, _)| r.as_str()),
            state.push.as_ref().map(|(_, rf)| rf.as_str()),
            state.push_url,
            state.expected,
            pub_state,
            pub_baseline,
            s.project_id, s.branch, s.base_branch, s.checkpoint_command, s.checkpoint_commit,
            s.checkpoint_sha256, s.checkpoint_bytes, s.setup_runner, s.setup_source, s.setup_path,
            s.setup_registration, s.setup_harness_enabled, s.git_present, s.git_resume, s.git_commit,
            s.git_commit_message, s.git_tag_kind, s.git_tag_name, s.git_push, s.git_remote,
        ],
    )?;
    if previous.is_none() {
        super::super::harnesses::save(db,super::super::harnesses::Owner::Git,key,&state.spec)?;
    }
    Ok(())
}

pub(in super::super) fn load_target_git_legacy(db: &Connection, key: &str) -> Result<Option<crate::target_git::Execution>> {
    let mut stmt = db.prepare(
        "SELECT path,before_oid,commit_oid,tag,push_remote,push_ref,push_url,expected,pub_state,pub_baseline,
            project_id,branch,base_branch,checkpoint_command,checkpoint_commit,checkpoint_sha256,checkpoint_bytes,
            setup_runner,setup_source,setup_path,setup_registration,setup_harness_enabled,
            git_present,git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote
         FROM target_git_executions WHERE id=?1"
    )?;
    let mut rows = stmt.query([key])?;
    let Some(r) = rows.next()? else { return Ok(None); };
    let push = match (r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?) {
        (Some(rem), Some(rf)) => Some((rem, rf)),
        _ => None,
    };
    let publication = match r.get::<_, String>(8)?.as_str() {
        "unknown" => crate::target_git::PushState::Unknown,
        "fresh" => crate::target_git::PushState::Fresh,
        "retryable" => crate::target_git::PushState::Retryable { baseline: r.get(9)? },
        "blocked" => crate::target_git::PushState::Blocked,
        other => anyhow::bail!("Unknown target_git pub_state {other}"),
    };
    let mut spec=decode_spec(r,10)?;
    super::super::harnesses::hydrate(db,super::super::harnesses::Owner::Git,key,&mut spec)?;
    Ok(Some(crate::target_git::Execution {
        path: PathBuf::from(r.get::<_, String>(0)?),
        before: r.get(1)?,
        commit: r.get(2)?,
        tag: r.get(3)?,
        push,
        push_url: r.get(6)?,
        expected: r.get(7)?,
        publication,
        spec,
    }))
}
