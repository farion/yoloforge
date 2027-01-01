use super::*;

/// Only current commands attached to this submission can explain its delay.
/// General project jobs and historical attempts are deliberately excluded.
pub(in crate::store) fn integration_blockers(
    db: &Connection,
    project: ProjectId,
) -> Result<BTreeMap<u64, Vec<String>>> {
    let mut statement = db.prepare(
        "SELECT i.sequence,i.status,p.paused,ce.blocker,pe.blocker,
            EXISTS(SELECT 1 FROM questions q
                WHERE q.command_id IN (i.merger_command,i.merger_prepare)
                  AND q.state IN ('pending','rejected') AND q.orchestration_note<>$2),
            (c.state IS NOT DISTINCT FROM 'failed' OR prep.state IS NOT DISTINCT FROM 'failed')
        FROM project_integrations i JOIN projects p ON p.id=i.project_id
        LEFT JOIN commands c ON c.id=i.merger_command
        LEFT JOIN commands prep ON prep.id=i.merger_prepare
        LEFT JOIN factory_merger_executions ce ON ce.command_id=c.id
        LEFT JOIN factory_merger_executions pe ON pe.command_id=prep.id
        WHERE i.project_id=$1 AND i.status<>'integrated' ORDER BY i.sequence",
    )?;
    let mut blockers = BTreeMap::new();
    for row in statement.query_map(
        params![project.to_string(), QUESTION_AUTOMATION_PENDING],
        |r| {
            Ok((
                r.get::<_, u64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, bool>(6)?,
            ))
        },
    )? {
        let (sequence, status, paused, execution, preparation, question, failed) = row?;
        let reasons = integration_blockers_for(
            &status,
            paused,
            execution.as_deref(),
            preparation.as_deref(),
            question,
            failed,
        );
        if !reasons.is_empty() {
            blockers.insert(sequence, reasons.into_iter().map(str::to_owned).collect());
        }
    }
    Ok(blockers)
}

fn integration_blockers_for<'a>(
    status: &str,
    paused: bool,
    execution: Option<&'a str>,
    preparation: Option<&'a str>,
    question: bool,
    command_failed: bool,
) -> Vec<&'a str> {
    if status == "integrated" {
        return Vec::new();
    }
    let mut reasons = Vec::new();
    if paused {
        reasons.push("paused");
    }
    if question {
        reasons.push("question");
    }
    for reason in execution.into_iter().chain(preparation) {
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    if command_failed && reasons.is_empty() {
        reasons.push("agent_failed");
    }
    reasons
}

pub(in crate::store) fn apply_integration_blocker(
    item: &mut wire::Integration,
    blockers: &BTreeMap<u64, Vec<String>>,
    model_available: bool,
) {
    if item.status == wire::IntegrationStatus::Integrated {
        return;
    }
    if let Some(reason) = blockers
        .get(&item.sequence)
        .and_then(|reasons| reasons.first())
    {
        item.blocker = Some(reason.clone());
        item.working = false;
    } else if !item.working && item.status == wire::IntegrationStatus::Conflict {
        item.blocker = Some(
            if model_available {
                "preparing"
            } else {
                "model_missing"
            }
            .into(),
        );
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/store/project_sync_storage/blockers.rs"]
mod tests;
