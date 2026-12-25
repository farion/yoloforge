impl Backend {
#[cfg(test)]
    pub(crate) fn use_manual_snapshots_for_test(&mut self) {
        self.manual_snapshots = true;
    }

#[cfg(test)]
    pub(crate) fn emit_for_test(&self, event: Event) {
        self.sender().send(event);
    }
}
