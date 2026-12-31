impl Store {
    #[cfg(test)]
    pub(crate) fn sync_ack(&self, runner: RunnerId, id: ProjectId, oid: &str) -> Result<()> {
        self.sync_report(runner, id, oid, None)
    }
}
