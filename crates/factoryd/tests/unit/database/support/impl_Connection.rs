impl Connection<'_> {
    /// Driver query/execute calls and explicit prepare calls, not protocol
    /// round-trips. Test-only so production connection behavior is unchanged.
    #[cfg(test)]
    pub(crate) fn test_statement_counts(&self) -> (u64, u64) {
        (
            self.statement_counts.0.load(Ordering::Relaxed),
            self.statement_counts.1.load(Ordering::Relaxed),
        )
    }
}
