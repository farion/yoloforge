// Runner results acquire tickets before changing command state. Both command
// and integration triggers write the same integration_read_revisions row.
// Take the same ticket locks before any claim, Git journal or publication write.
fn lock_integration_tickets(
    db: &Transaction<'_>,
    project: ProjectId,
    ids: impl IntoIterator<Item = u64>,
) -> Result<()> {
    let ids = ids.into_iter().map(|id| id.to_string()).collect::<Vec<_>>();
    db.prepare("WITH sources AS MATERIALIZED (
        SELECT command_id FROM project_integrations WHERE project_id=$1
            AND sequence=ANY($2::text[]::bigint[]) AND command_id IS NOT NULL
        ), owners AS (
            SELECT command_id FROM sources
            UNION ALL SELECT a.command_id FROM command_agents a JOIN sources s ON s.command_id=a.merge_source
            UNION ALL SELECT a.command_id FROM command_agents a JOIN sources s ON s.command_id=a.approved_publication_source
            UNION ALL SELECT a.command_id FROM command_agents a JOIN command_agents p ON p.command_id=a.merge_parent
                JOIN sources s ON s.command_id=p.merge_source
        )
        SELECT t.id FROM tickets t WHERE t.project_id=$1 AND t.execution_command IN (SELECT command_id FROM owners)
        ORDER BY t.id FOR NO KEY UPDATE OF t")?
        .query_map(params![project.to_string(),ids],|_|Ok(()))?.collect::<pg::Result<()>>()?;
    Ok(())
}

fn base(db: &Connection, project: ProjectId) -> Result<String> {
    db.query_row("SELECT s.head FROM project_sync s JOIN active_projects p ON p.id=s.project_id
        WHERE s.project_id=$1 AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)",
        [project.to_string()], |r| r.get::<_, Option<String>>(0)).optional()?.flatten()
        .ok_or(StoreError::Invalid("Bestätigter Factory-Stand fehlt; Projekt-Sync in der Projektsynchronisierung prüfen"))
}

/// A failed/rebased candidate is the next required source, not a new
/// submission identity. Keep oid unchanged for receipt replay and deduplication.
fn repair_source(row: &wire::Integration) -> &str {
    row.resolution.as_deref().unwrap_or(&row.oid)
}

impl Store {
    pub(crate) fn integrations(
        &self,
        project: ProjectId,
        query: wire::IntegrationQuery,
    ) -> Result<wire::IntegrationPage> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let boundary = if query.pending_only {
            "AND i.status<>'integrated' ORDER BY i.sequence ASC LIMIT 1"
        } else {
            "ORDER BY i.sequence DESC LIMIT 33"
        };
        let fields = FIELDS
            .split(',')
            .map(|field| format!("i.{field}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut stmt = db.prepare(&format!("SELECT {fields}, ({PERSONAL_RETRYABLE}),
            (i.processing_until_ms>$3 OR EXISTS(SELECT 1 FROM commands c
                WHERE c.id IN (i.merger_prepare,i.merger_command) AND c.state='accepted'
                AND (EXISTS(SELECT 1 FROM factory_merger_executions e WHERE e.command_id=c.id AND e.blocker IS NULL)
                    OR EXISTS(SELECT 1 FROM live_automatic_runners w WHERE w.runner_id=c.runner_id AND w.seen_ms>=$3-$4)))),
            i.processing_failed
            FROM project_integrations i
            WHERE i.project_id=$1 AND i.sequence<$2 {boundary}"))?;
        let mut entries = stmt
            .query_map(
                params![
                    project.to_string(),
                    query.before.unwrap_or(i64::MAX as u64),
                    super::super::unix_ms(),
                    RUNNER_LEASE_MS
                ],
                |row| {
                    let mut item = decode(row)?;
                    item.merger_retry_available = row.get(8)?;
                    item.working = row.get(9)?;
                    if item.status != Status::Integrated && row.get::<_, bool>(10)? {
                        item.blocker = Some("git_failed".into());
                    }
                    Ok(item)
                },
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        let next_before = if entries.len() == 33 {
            entries.pop();
            entries.last().map(|r| r.sequence)
        } else {
            None
        };
        let paused: bool = db.query_row(
            "SELECT paused FROM active_projects WHERE id=$1",
            [project.to_string()],
            |r| r.get(0),
        )?;
        let worker = true; // Execution is owned by this Factory, not a registered Runner.
        let previous_failed: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_mergers m JOIN commands c ON c.id=m.command_id
            WHERE m.project_id=$1 AND c.state='failed')",
            [project.to_string()],
            |r| r.get(0),
        )?;
        let execution_blocker = db
            .query_row(
                "SELECT e.blocker FROM project_mergers m JOIN factory_merger_executions e
            ON e.command_id=COALESCE(m.command_id,m.prepare_id) WHERE m.project_id=$1",
                [project.to_string()],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let model = match models::role_selection(&db, project, MERGER_ROLE).and_then(|selection| {
            if let Some(model) = &selection {
                models::require_available(&db, model)?;
            }
            Ok(selection)
        }) {
            Ok(Some(_)) => true,
            Ok(None) | Err(StoreError::Invalid(_)) => false,
            Err(e) => return Err(e),
        };
        for item in &mut entries {
            if item.status == Status::Integrated {
                continue;
            }
            if paused {
                item.blocker = Some("paused".into());
            } else if !item.working && item.status == Status::Conflict {
                item.blocker = execution_blocker.clone().or_else(|| {
                    Some(
                        if item.merger_retry_available {
                            "agent_failed"
                        } else if !worker {
                            "worker_missing"
                        } else if !model {
                            "model_missing"
                        } else if previous_failed {
                            "project_merger_failed"
                        } else {
                            "preparing"
                        }
                        .into(),
                    )
                });
            }
        }
        let repo = self.2.join(project.to_string());
        let factory_git_path = repo
            .canonicalize()
            .ok()
            .and_then(|path| path.into_os_string().into_string().ok());
        Ok(wire::IntegrationPage {
            entries,
            next_before,
            factory_git_path,
            factory_filesystem: wire::FilesystemScope::current(),
            runner_storage: Default::default(),
        })
    }
}
