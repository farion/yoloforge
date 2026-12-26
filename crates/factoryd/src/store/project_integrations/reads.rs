// Integration list projections, in the existing Store module context.
impl Store {
    pub(crate) fn integrations(&self, project: ProjectId, query: wire::IntegrationQuery) -> Result<wire::IntegrationPage> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        let boundary=if query.pending_only {"AND i.status<>'integrated' ORDER BY i.sequence ASC LIMIT 1"}
            else {"ORDER BY i.sequence DESC LIMIT 33"};
        let fields=FIELDS.split(',').map(|field|format!("i.{field}")).collect::<Vec<_>>().join(",");
        let mut stmt = db.prepare(&format!("SELECT {fields}, ({PERSONAL_RETRYABLE}),
            (i.processing_until_ms>$3 OR EXISTS(SELECT 1 FROM commands c
                WHERE c.id IN (i.merger_prepare,i.merger_command) AND c.state='accepted'
                AND (EXISTS(SELECT 1 FROM factory_merger_executions e WHERE e.command_id=c.id AND e.blocker IS NULL)
                    OR EXISTS(SELECT 1 FROM live_automatic_runners w WHERE w.runner_id=c.runner_id AND w.seen_ms>=$3-$4)))),
            i.processing_failed
            FROM project_integrations i
            WHERE i.project_id=$1 AND i.sequence<$2 {boundary}"))?;
        let mut entries = stmt.query_map(params![project.to_string(),query.before.unwrap_or(i64::MAX as u64),super::super::unix_ms(),RUNNER_LEASE_MS], |row| {
            let mut item = decode(row)?;
            item.merger_retry_available = row.get(8)?;
            item.working = row.get(9)?;
            if item.status!=Status::Integrated && row.get::<_,bool>(10)? {item.blocker=Some("git_failed".into());}
            Ok(item)
        })?
            .collect::<pg::Result<Vec<_>>>()?;
        let next_before = if entries.len() == 33 { entries.pop(); entries.last().map(|r| r.sequence) } else { None };
        let paused:bool=db.query_row("SELECT paused FROM active_projects WHERE id=$1",[project.to_string()],|r|r.get(0))?;
        let worker=true; // Execution is owned by this Factory, not a registered Runner.
        let previous_failed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_mergers m JOIN commands c ON c.id=m.command_id
            WHERE m.project_id=$1 AND c.state='failed')",[project.to_string()],|r|r.get(0))?;
        let execution_blocker=db.query_row("SELECT e.blocker FROM project_mergers m JOIN factory_merger_executions e
            ON e.command_id=COALESCE(m.command_id,m.prepare_id) WHERE m.project_id=$1",
            [project.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
        let model=match models::role_selection(&db,project,MERGER_ROLE).and_then(|selection| {
            if let Some(model)=&selection {models::require_available(&db,model)?;}
            Ok(selection)
        }) {
            Ok(Some(_))=>true,Ok(None)|Err(StoreError::Invalid(_))=>false,Err(e)=>return Err(e),
        };
        for item in &mut entries {
            if item.status==Status::Integrated {continue;}
            if paused {item.blocker=Some("paused".into());}
            else if !item.working && item.status==Status::Conflict {
                item.blocker=execution_blocker.clone().or_else(||Some(if item.merger_retry_available {"agent_failed"}
                    else if !worker {"worker_missing"} else if !model {"model_missing"}
                    else if previous_failed {"project_merger_failed"} else {"preparing"}.into()));
            }
        }
        let repo = self.2.join(project.to_string());
        let factory_git_path = repo.canonicalize().ok().and_then(|path| path.into_os_string().into_string().ok());
        Ok(wire::IntegrationPage { entries, next_before, factory_git_path,
            factory_filesystem: wire::FilesystemScope::current(), runner_storage: Default::default() })
    }

}
