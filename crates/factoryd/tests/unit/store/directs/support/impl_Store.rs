impl Store {
    #[cfg(test)]
    pub(crate) fn release_agent(
        &self,
        _project_id: ProjectId,
        _candidates: Vec<release_protocol::AvailableRunner>,
    ) -> Result<Direct> {
        Err(StoreError::NotFound)
    }
}
