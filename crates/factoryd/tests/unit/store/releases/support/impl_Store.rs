impl Store {
    #[cfg(test)]
    pub(crate) fn active_release_runners(
        &self,
    ) -> Result<std::collections::BTreeSet<(RunnerId, RegistrationId)>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        self.active_release_runners_in(&db)
    }

    #[cfg(test)]
    pub(crate) fn release_overview(
        &self,
        id: ProjectId,
        runners: Vec<AvailableRunner>,
    ) -> Result<Overview> {
        self.release_overview_page(id, runners, None)
    }
}
