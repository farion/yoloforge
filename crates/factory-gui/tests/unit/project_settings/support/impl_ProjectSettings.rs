impl ProjectSettings {
    #[cfg(test)]
    fn is_saving(&self) -> bool {
        self.batch.as_ref().is_some_and(|batch| !batch.retry_needed)
    }
}
