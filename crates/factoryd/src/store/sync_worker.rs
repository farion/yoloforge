use super::*;

impl Store {
    /// Keep receive-pack from opening thousands of loose transport refs on
    /// every advertisement. Git owns the locks and preserves concurrent updates.
    pub(crate) fn pack_sync_refs(&self, project: ProjectId) -> Result<()> {
        let repo = self.2.join(project.to_string());
        if !repo.join("HEAD").is_file() {
            return Ok(());
        }
        project_sync::checked(&repo, &["pack-refs", "--all"])?;
        Ok(())
    }

    pub(crate) fn connected_sync_desktops(&self) -> Vec<RequestId> {
        self.0
            .work_wakeups
            .sync
            .connected_desktops()
            .into_iter()
            .filter_map(|id| id.parse().ok())
            .collect()
    }
    pub(crate) fn sync_events(&self) -> tokio::sync::watch::Receiver<RequestId> {
        self.0.work_wakeups.sync.subscribe()
    }

    pub(crate) fn signal_sync_event(&self) {
        self.0.work_wakeups.sync.signal();
    }

    pub(crate) fn sync_desktop_connected(&self, id: RequestId) {
        self.0.work_wakeups.sync.desktop_connected(id);
    }

    pub(crate) fn invalidate_runner_sync(&self, runner: RunnerId) -> Result<()> {
        self.0.get().map_err(|_| StoreError::Internal)?.execute(
            "DELETE FROM project_sync_ready WHERE runner_id=$1",
            [runner.to_string()],
        )?;
        Ok(())
    }
    /// Rebuild ephemeral observations once after restart. Commit notifications
    /// are already queued, so mutations during this scan cannot be lost.
    pub fn initialize_sync_work(&self) -> Result<()> {
        let projects = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            let mut statement = db.prepare("SELECT id FROM active_projects")?;
            statement
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<pg::Result<Vec<_>>>()?
                .into_iter()
                .map(|id| id.parse().map_err(|_| StoreError::Internal))
                .collect::<Result<Vec<ProjectId>>>()?
        };
        self.0.work_wakeups.sync.enqueue(projects);
        Ok(())
    }

    pub async fn next_sync_work(&self) -> std::collections::BTreeSet<ProjectId> {
        self.0.work_wakeups.sync.next().await
    }
}
