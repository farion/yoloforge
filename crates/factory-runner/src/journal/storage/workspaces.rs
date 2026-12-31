use super::*;

pub(in super::super) fn save_workspace(
    db: &Transaction<'_>,
    stream_key: &str,
    plan: &crate::workspace::Plan,
) -> Result<()> {
    let previous = load_workspace(db, stream_key)?;
    ensure!(
        previous.as_ref().is_none_or(|old| old.spec == plan.spec),
        "Pinned workspace inputs changed; restore the original plan before retrying"
    );
    let spec_id =
        super::super::command_inputs::save_workspace_spec(db, Some(stream_key), &plan.spec)?;
    db.execute(
        "INSERT INTO workspaces(stream_id,repository,common_dir,path,commit_oid,ready,spec_id)
         VALUES(?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(stream_id) DO UPDATE SET
            repository=excluded.repository,common_dir=excluded.common_dir,path=excluded.path,
            commit_oid=excluded.commit_oid,ready=excluded.ready,spec_id=excluded.spec_id",
        params![
            stream_key,
            plan.repository
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("Non-UTF8 repository path"))?,
            plan.common_dir
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("Non-UTF8 common_dir path"))?,
            plan.path
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("Non-UTF8 workspace path"))?,
            plan.commit,
            i64::from(plan.ready),
            spec_id,
        ],
    )?;
    Ok(())
}

pub(in super::super) fn load_workspace(
    db: &Connection,
    stream_key: &str,
) -> Result<Option<crate::workspace::Plan>> {
    let mut stmt = db.prepare(
        "SELECT repository,common_dir,path,commit_oid,ready,spec_id FROM workspaces WHERE stream_id=?1")?;
    let mut rows = stmt.query([stream_key])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let spec_id: String = r.get(5)?;
    let spec=super::super::command_inputs::load_workspace_spec(db,&spec_id)?.with_context(||
        format!("Workspace {stream_key}: specification version {spec_id} is missing; restore the journal"))?;
    Ok(Some(crate::workspace::Plan {
        repository: PathBuf::from(r.get::<_, String>(0)?),
        common_dir: PathBuf::from(r.get::<_, String>(1)?),
        path: PathBuf::from(r.get::<_, String>(2)?),
        commit: r.get(3)?,
        ready: r.get::<_, i64>(4)? != 0,
        spec,
    }))
}
