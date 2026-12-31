impl Store {
    #[cfg(test)]
    fn observe_automatic_runner(
        &self,
        id: RunnerId,
        ready: bool,
        local_source: bool,
        checkpoint: bool,
    ) -> Result<()> {
        self.observe_automatic_runner_location(id, ready, local_source, checkpoint, false)
    }

    #[cfg(test)]
    pub(crate) fn observe_automatic_runner_location(
        &self,
        id: RunnerId,
        ready: bool,
        local_source: bool,
        checkpoint: bool,
        server_runner: bool,
    ) -> Result<()> {
        self.observe_runner_hardware(
            id,
            ready,
            local_source,
            checkpoint,
            server_runner,
            false,
            None,
        )
    }
}
