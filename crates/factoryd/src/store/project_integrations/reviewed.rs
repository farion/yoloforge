// Only the original reviewed snapshot can advance on a clean Git merge.
// Agent resolutions and repaired candidates contain additional, unreviewed work.
fn reviewed_tip(source: &str, command: Option<CommandId>, resolution: Option<&str>) -> bool {
    resolution.is_none() && command.is_some_and(|id| source == format!("intent/{id}"))
}

fn publish_reviewed(
    db: &Transaction<'_>,
    project: ProjectId,
    sequence: u64,
    head: &str,
    commit: &str,
) -> Result<wire::Integration> {
    advance(db, project, head, commit)?;
    let row = db.query_row(
        &format!(
            "UPDATE project_integrations SET status='integrated',
        base_oid=$1,result_oid=$2,processing_token=NULL,processing_until_ms=0,
        processing_failed=false,retry_after_ms=0
        WHERE sequence=$3 AND project_id=$4 AND status='queued' AND resolution_oid IS NULL
        RETURNING {FIELDS}"
        ),
        params![head, commit, sequence, project.to_string()],
        decode,
    )?;
    super::git_journal::milestone(
        db,
        project,
        sequence,
        MergerIntegrationStep::FactoryMerged,
        commit,
        None,
        None,
    )?;
    super::intent_state::integration_transition(db, project, sequence)?;
    Ok(row)
}
