//! Operator-only adoption of independently audited historical Git deliveries.
//! Never synthesizes Runner receipts or changes native command outcomes.
use super::*;
use serde::Deserialize;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyCompletionProof {
    pub request_id: RequestId,
    pub ticket: TicketId,
    pub expected_revision: Revision,
    pub command: CommandId,
    pub source: CommandId,
    pub project: ProjectId,
    pub target_runner: RunnerId,
    pub target_path: String,
    pub target_revision: u64,
    pub branch: String,
    pub snapshot: String,
    pub integrated: String,
    pub observed_main: String,
    /// Explicit operator recovery after reviewing a replacement on main.
    #[serde(default)]
    pub replacement_reason: Option<String>,
}

fn validate(proof: &LegacyCompletionProof) -> Result<()> {
    if [&proof.snapshot, &proof.integrated, &proof.observed_main]
        .iter()
        .any(|oid| !valid_git_oid(oid))
        || proof.snapshot.len() != proof.integrated.len()
        || proof.snapshot.len() != proof.observed_main.len()
        || proof.branch.is_empty()
        || proof.target_path.is_empty()
        || proof.target_revision == 0
        || proof.replacement_reason.as_ref().is_some_and(|reason| {
            reason.trim().is_empty() || reason.len() > 1024 || reason.chars().any(char::is_control)
        })
    {
        return Err(StoreError::Invalid("Invalid historical delivery proof"));
    }
    Ok(())
}

fn subject(db: &Connection, proof: &LegacyCompletionProof) -> Result<Ticket> {
    let ticket = relational::load_visible_ticket(db, proof.ticket)?;
    if ticket.revision != proof.expected_revision {
        return Err(StoreError::RevisionConflict(ticket.revision));
    }
    if !matches!(
        ticket.status,
        TicketState::StateUnresolved | TicketState::LegacyFactoryConfirmed
    ) || ticket.project_id != proof.project
        || ticket.execution_command != Some(proof.command)
        || ticket.draft
    {
        return Err(StoreError::WorkConflict);
    }
    let eligible: bool = db.query_row(
        "SELECT EXISTS(
        SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
        JOIN command_results r ON r.command_id=c.id
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
        JOIN project_main_targets mt ON mt.project_id=s.project_id
        JOIN active_projects p ON p.id=s.project_id
        WHERE c.id=$1 AND c.state='succeeded' AND r.publication_confirmed
        AND s.project_id=$2 AND s.runner_id=c.runner_id AND s.ownership_epoch=c.ownership_epoch
        AND COALESCE(a.merge_source,parent.merge_source,a.approved_publication_source,c.id)=$3
        AND mt.runner_id=$4 AND mt.path=$5 AND mt.revision=$6 AND mt.branch=$7 AND p.base_branch=$7
        AND NOT EXISTS(SELECT 1 FROM commands live WHERE live.stream_id=c.stream_id
            AND live.state IN ('pending','accepted'))
        AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id
            AND q.state IN ('pending','answer_queued','rejected','unknown'))
        AND NOT EXISTS(SELECT 1 FROM draft_resets reset WHERE reset.stream_id=c.stream_id)
        AND NOT EXISTS(SELECT 1 FROM publication_recovery_holds hold WHERE hold.project_id=$2
            AND hold.expires_ms>$8))",
        params![
            proof.command.to_string(),
            proof.project.to_string(),
            proof.source.to_string(),
            proof.target_runner.to_string(),
            proof.target_path,
            proof.target_revision,
            proof.branch,
            crate::unix_ms()
        ],
        |r| r.get(0),
    )?;
    if !eligible {
        return Err(StoreError::WorkConflict);
    }
    Ok(ticket)
}

impl Store {
    /// Connect without migrations or startup recovery, requiring the current schema.
    pub fn open_maintenance(path: &Path) -> anyhow::Result<Self> {
        Self::open_maintenance_schema(path, SCHEMA_VERSION)
    }

    fn open_maintenance_schema(path: &Path, expected: u32) -> anyhow::Result<Self> {
        anyhow::ensure!(
            std::env::var("DATABASE_URL").is_ok_and(|url| !url.is_empty()),
            "DATABASE_URL for the existing Factory is required; embedded databases are forbidden"
        );
        let db = Connection::open(path)?;
        let version: u32 = db.query_row("SELECT version FROM factory_schema", [], |r| r.get(0))?;
        anyhow::ensure!(
            version == expected,
            "Maintenance requires existing schema {expected}, got {version}"
        );
        let mut git = path.as_os_str().to_os_string();
        git.push(".project-sync");
        Ok(Self(
            Arc::new(pg::Pool::new(db)?),
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(git.into()),
            None,
            Default::default(),
            Default::default(),
        ))
    }

    pub fn adopt_legacy_completion(
        &self,
        proof: &LegacyCompletionProof,
        apply: bool,
    ) -> Result<Option<u64>> {
        validate(proof)?;
        // All potentially expensive Git reads happen outside the writer lock.
        let head = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            subject(&db, proof)?;
            db.query_row(
                "SELECT head FROM project_sync WHERE project_id=$1",
                [proof.project.to_string()],
                |r| r.get::<_, Option<String>>(0),
            )?
            .ok_or(StoreError::WorkConflict)?
        };
        let repo = self.2.join(proof.project.to_string());
        for required in [&proof.snapshot, &proof.integrated] {
            if !super::project_sync::ancestor(&repo, required, &head)? {
                return Err(StoreError::Invalid(
                "Historical snapshot or integration is not present in the confirmed Factory history"));
            }
        }
        if !apply {
            return Ok(None);
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut ticket = subject(&tx, proof)?;
        let unchanged: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_sync WHERE project_id=$1 AND head=$2)",
            params![proof.project.to_string(), head],
            |r| r.get(0),
        )?;
        if !unchanged {
            return Err(StoreError::WorkConflict);
        }
        let existing: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_integrations WHERE command_id=$1)",
            [proof.source.to_string()],
            |r| r.get(0),
        )?;
        if existing {
            return Err(StoreError::WorkConflict);
        }
        let sequence: u64 = tx.query_row(
            "INSERT INTO project_integrations(project_id,source,command_id,oid,status,result_oid)
            VALUES($1,$2,$3,$4,'integrated',$5) RETURNING sequence",
            params![
                proof.project.to_string(),
                format!("intent/{}", proof.source),
                proof.source.to_string(),
                proof.snapshot,
                proof.integrated
            ],
            |r| r.get(0),
        )?;
        let (state, receipt) = adoption(proof, &mut ticket.routing_note);
        ticket.status = state;
        scheduler::save_ticket(&tx, &mut ticket)?;
        // Reuse the existing typed historical proof journal, not a generic payload.
        event(
            &tx,
            "publication.reconciled",
            ticket.id.to_string(),
            &receipt,
        )?;
        super::sync_targets::changed(&tx, proof.project)?;
        tx.commit()?;
        // The verified Factory history is authoritative; no Runner receipt.
        Ok(Some(sequence))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/legacy_completion/tests.rs"]
mod tests;

fn adoption(
    proof: &LegacyCompletionProof,
    note: &mut String,
) -> (TicketState, ReconcilePublication) {
    // Preserve the original migration note and native results in full.
    note.push_str("\nHistorische Git-Übernahme im Factory-Stand geprüft und relational zugeordnet; keine erneute Intent-Ausführung.");
    if let Some(reason) = &proof.replacement_reason {
        note.push_str(&format!(
            "\nGeprüfter Ersatzstand {}: {reason}",
            proof.snapshot
        ));
    }
    (
        TicketState::TargetMainConfirmed,
        ReconcilePublication {
            request_id: proof.request_id,
            expected_revision: proof.expected_revision,
            command_id: proof.command,
            base_branch: proof.branch.clone(),
            integrated_snapshot: proof.snapshot.clone(),
            target_commit: proof.observed_main.clone(),
        },
    )
}
