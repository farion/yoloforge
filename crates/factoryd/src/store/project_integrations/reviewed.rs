// Review is not project validation. The first complete merge (including any
// conflict resolution) is handed to the Intent's single validation budget.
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
    let row = db.query_row(
        &format!(
            "UPDATE project_integrations SET status='proposed',
        base_oid=$1,resolution_oid=$2,processing_token=NULL,processing_until_ms=0,
        processing_failed=false,retry_after_ms=0
        WHERE sequence=$3 AND project_id=$4 AND status='queued' AND resolution_oid IS NULL
        RETURNING {FIELDS}"
        ),
        params![head, commit, sequence, project.to_string()],
        decode,
    )?;
    super::project_checks::queue(db, sequence, commit)?;
    super::intent_state::integration_transition(db, project, sequence)?;
    super::sync_targets::changed(db, project)?;
    Ok(row)
}
